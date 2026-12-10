"""Simulated VRChat to test the OSCQuery path without opening the game.

Does what VRChat does toward an OSCQuery application, all on the loopback
interface and on a test mDNS port (nothing goes out to the network):

  1. Announces itself over mDNS as `VRChat-Client-XXXXXX`, with an OSC service
     (where it receives) and an OSCQuery one (HTTP), and asks who else is there.
  2. Applies to each response the discovery rule of the reference library
     (vrc-oscquery-lib, `Zeroconf/MeaModDiscovery.cs`): there has to be a
     record with the service name among the answers; for each SRV, the first
     label is the instance and the rest has to be exactly the service name;
     the address comes from the first A record of the same message; an SRV
     with TTL 0 removes the instance, and an already known instance is not
     updated.
  3. Asks each new OSCQuery service for `?HOST_INFO` and the tree; if the
     tree offers `/avatar`, sends to it over OSC on the port it indicated.
  4. Serves its own tree over HTTP with the values of the prop's parameters,
     and logs everything it receives over OSC.

The mDNS messages are built and read with dnspython, which shares no code
with the app: if the two understand each other, the format is the right one.

What this simulator cannot tell is whether the real VRChat behaves the same
as the reference library. That is checked with the game.

Usage (with the Python that has dnspython installed):

    python vrchat_sim.py --mdns-port 25353 --seconds 30 [--expect-sensor 3]

The app, in its debug build, uses that same port with the environment
variable VRCAM_MDNS_LOOPBACK=25353.
Exits with code 0 if all the checks passed.
"""

import argparse
import json
import random
import socket
import struct
import sys
import threading
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import dns.flags
import dns.message
import dns.rdatatype
import dns.rrset

GROUP = "224.0.0.251"
LOOPBACK = "127.0.0.1"
SERVICE_OSC = "_osc._udp.local"
SERVICE_JSON = "_oscjson._tcp.local"
PREFIX = "/avatar/parameters/VRCam/"

START = time.monotonic()
LOCK = threading.Lock()


def note(text):
    with LOCK:
        print(f"VRCHAT-SIM {time.monotonic() - START:6.2f}  {text}", flush=True)


# ---- OSC, just enough -------------------------------------------------------


def osc_string(text):
    data = text.encode() + b"\0"
    return data + b"\0" * (-len(data) % 4)


def osc_message(address, *values):
    tags, body = ",", b""
    for value in values:
        if isinstance(value, bool):
            tags += "T" if value else "F"
        elif isinstance(value, int):
            tags += "i"
            body += struct.pack(">i", value)
        elif isinstance(value, float):
            tags += "f"
            body += struct.pack(">f", value)
        else:
            tags += "s"
            body += osc_string(value)
    return osc_string(address) + osc_string(tags) + body


def osc_read_string(data, at):
    end = data.index(b"\0", at)
    return data[at:end].decode(errors="replace"), (end + 4) & ~3


def osc_decode(data):
    address, at = osc_read_string(data, 0)
    tags, at = osc_read_string(data, at)
    values = []
    for tag in tags[1:]:
        if tag == "i":
            values.append(struct.unpack_from(">i", data, at)[0])
            at += 4
        elif tag == "f":
            values.append(struct.unpack_from(">f", data, at)[0])
            at += 4
        elif tag in "TF":
            values.append(tag == "T")
        elif tag == "s":
            text, at = osc_read_string(data, at)
            values.append(text)
    return address, values


# ---- The tree VRChat offers over HTTP ----------------------------------------


def node(path, type_tag, value):
    return {"FULL_PATH": path, "ACCESS": 3, "TYPE": type_tag, "VALUE": [value]}


def vrcam_tree(state):
    contents = {
        "On": node(PREFIX + "On", "T" if state["On"] else "F", state["On"]),
        "Left": node(PREFIX + "Left", "T" if state["Left"] else "F", state["Left"]),
        "Sensor": node(PREFIX + "Sensor", "i", state["Sensor"]),
        # Trigger events: the app must not react to their stored value.
        "Half": node(PREFIX + "Half", "T", True),
        "Full": node(PREFIX + "Full", "T", True),
        "AFLock": node(PREFIX + "AFLock", "T", True),
    }
    return {"FULL_PATH": PREFIX.rstrip("/"), "ACCESS": 0, "CONTENTS": contents}


class Sim:
    def __init__(self, args):
        self.args = args
        self.name = "VRChat-Client-%06X" % random.randrange(1 << 24)
        self.state = {"On": True, "Left": False, "Sensor": args.menu_sensor}
        self.http_requests = []
        self.received = []  # (seconds, address, values)
        self.accepted = {}  # service -> {instance: (ip, port)}
        self.removed = []
        self.rejected = 0
        self.responses_after_query = 0
        self.queried_at = None
        self.own_queries = []
        self.own_pending = 0
        self.first_seen = None
        self.app = None  # (ip, OSC port) of the app
        self.host_info = None
        self.tree_has_avatar = False
        self.app_queries = 0
        self.stop = False

        self.mdns = socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_UDP)
        self.mdns.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.mdns.bind((LOOPBACK, args.mdns_port))
        member = socket.inet_aton(GROUP) + socket.inet_aton(LOOPBACK)
        self.mdns.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, member)
        self.mdns.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_IF, socket.inet_aton(LOOPBACK))
        self.mdns.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_LOOP, 1)
        self.mdns.settimeout(0.1)

        self.osc_in = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.osc_in.bind((LOOPBACK, 0))
        self.osc_in.setblocking(False)
        self.osc_out = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)

        sim = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                sim.http_requests.append(self.path)
                path, _, query = self.path.partition("?")
                if "HOST_INFO" in query:
                    body = {
                        "NAME": sim.name,
                        "EXTENSIONS": {"ACCESS": True, "CLIPMODE": False, "RANGE": True, "TYPE": True, "VALUE": True},
                        "OSC_IP": LOOPBACK,
                        "OSC_PORT": sim.osc_port,
                        "OSC_TRANSPORT": "UDP",
                    }
                elif path.rstrip("/") == PREFIX.rstrip("/"):
                    body = vrcam_tree(sim.state)
                elif path.rstrip("/") == "/avatar/parameters":
                    body = {"FULL_PATH": "/avatar/parameters", "ACCESS": 0, "CONTENTS": {"VRCam": vrcam_tree(sim.state)}}
                else:
                    self.send_error(404, "OSC Path not found")
                    return
                data = json.dumps(body).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def log_message(self, *_):
                pass

        self.http = ThreadingHTTPServer((LOOPBACK, 0), Handler)
        threading.Thread(target=self.http.serve_forever, daemon=True).start()

    @property
    def osc_port(self):
        return self.osc_in.getsockname()[1]

    @property
    def http_port(self):
        return self.http.server_address[1]

    # ---- mDNS ----

    def multicast(self, wire):
        self.mdns.sendto(wire, (GROUP, self.args.mdns_port))

    def advert(self, service, short, port, ttl=120):
        instance = f"{self.name}.{service}."
        host = f"{self.name}.{short}.local."
        message = dns.message.Message(id=0)
        message.flags = dns.flags.QR | dns.flags.AA
        message.answer.append(dns.rrset.from_text(service + ".", ttl, "IN", "PTR", instance))
        message.additional.append(dns.rrset.from_text(instance, ttl, "IN", "SRV", f"0 0 {port} {host}"))
        message.additional.append(dns.rrset.from_text(instance, ttl, "IN", "TXT", '"txtvers=1"'))
        message.additional.append(dns.rrset.from_text(host, ttl, "IN", "A", LOOPBACK))
        return message.to_wire()

    def announce(self, ttl=120):
        self.multicast(self.advert(SERVICE_OSC, "osc", self.osc_port, ttl))
        self.multicast(self.advert(SERVICE_JSON, "oscjson", self.http_port, ttl))

    def ask(self):
        self.own_queries = []
        for service in (SERVICE_OSC, SERVICE_JSON):
            query = dns.message.make_query(service + ".", dns.rdatatype.PTR)
            query.id = 0
            query.flags = 0
            self.own_queries.append(query.to_wire())
            self.multicast(self.own_queries[-1])
        # Each own query comes back once through the group.
        self.own_pending = len(self.own_queries)
        self.queried_at = time.monotonic()

    def discovery_rule(self, message):
        """The rule of `MeaModDiscovery.OnRemoteServiceInfo` and `AddMatchedService`."""
        plain = lambda name: name.to_text(omit_final_dot=True)
        if not any(plain(rrset.name) in (SERVICE_OSC, SERVICE_JSON) for rrset in message.answer):
            return False
        records = [(rrset, rdata) for rrset in message.additional + message.answer for rdata in rrset]
        addresses = [rdata.address for rrset, rdata in records if rrset.rdtype == dns.rdatatype.A]
        used = False
        for rrset, rdata in records:
            if rrset.rdtype != dns.rdatatype.SRV:
                continue
            labels = [label.decode() for label in rrset.name.labels if label]
            instance, service = labels[0], ".".join(labels[1:])
            if instance == self.name or service not in (SERVICE_OSC, SERVICE_JSON):
                continue
            known = self.accepted.setdefault(service, {})
            if rrset.ttl == 0:
                if known.pop(instance, None):
                    self.removed.append((service, instance))
                    note(f"removal of {instance} ({service})")
                used = True
                continue
            if not addresses:
                # `ipAddressList.First()` fails without an A record: the service is not added.
                self.rejected += 1
                note(f"REJECTED {instance}: the message carries no A record")
                continue
            used = True
            if instance in known:
                continue  # a known instance is not updated
            known[instance] = (addresses[0], rdata.port)
            self.first_seen = self.first_seen or time.monotonic()
            note(f"service accepted: {instance} ({service}) at {addresses[0]}:{rdata.port}")
            if service == SERVICE_JSON:
                threading.Thread(target=self.read_service, args=(instance, addresses[0], rdata.port), daemon=True).start()
        return used

    def read_service(self, instance, ip, port):
        """What VRChat does with a new OSCQuery service: read where to send and what it wants."""
        try:
            with urllib.request.urlopen(f"http://{ip}:{port}/?HOST_INFO", timeout=3) as reply:
                info = json.loads(reply.read())
            with urllib.request.urlopen(f"http://{ip}:{port}/", timeout=3) as reply:
                tree = json.loads(reply.read())
        except Exception as problem:  # noqa: BLE001 - any failure is reported
            note(f"ERROR reading the service of {instance}: {problem}")
            return
        self.host_info = info
        self.tree_has_avatar = "avatar" in tree.get("CONTENTS", {})
        note(f"HOST_INFO of {instance}: {json.dumps(info, sort_keys=True)}")
        note(f"tree of {instance}: offers /avatar = {self.tree_has_avatar}")
        if self.tree_has_avatar and info.get("OSC_PORT"):
            self.app = (info.get("OSC_IP", ip), int(info["OSC_PORT"]), time.monotonic())

    def send_osc(self, address, *values):
        if self.app:
            self.osc_out.sendto(osc_message(address, *values), self.app[:2])

    # ---- Loop ----

    def run(self):
        note(f"{self.name}: receives OSC on {self.osc_port}, OSCQuery on {self.http_port}, mDNS on loopback:{self.args.mdns_port}")
        self.announce()
        self.ask()
        end = time.monotonic() + self.args.seconds
        script = [
            (0.5, lambda: self.send_osc("/avatar/change", "avtr_00000000-sim")),
            # Traffic that is not the prop's, like what VRChat sends all the time.
            (1.0, lambda: self.send_osc("/avatar/parameters/VelocityZ", 0.25)),
            (4.0, lambda: self.send_osc(PREFIX + "Half", True)),
            (4.6, lambda: self.send_osc(PREFIX + "Half", False)),
            (5.0, lambda: self.send_osc(PREFIX + "Sensor", 0)),
        ]
        done = 0
        next_ask = time.monotonic() + 3.0
        buffer = bytearray(9000)
        while time.monotonic() < end:
            try:
                size, _ = self.mdns.recvfrom_into(buffer)
                self.on_mdns(bytes(buffer[:size]))
            except socket.timeout:
                pass
            except ConnectionResetError:
                pass
            try:
                while True:
                    data, _ = self.osc_in.recvfrom(4096)
                    address, values = osc_decode(data)
                    self.received.append((time.monotonic() - START, address, values))
                    if sum(1 for _, a, _ in self.received if a == address) <= 2 or not address.endswith("/Link"):
                        note(f"OSC received: {address} {values}")
            except (BlockingIOError, ConnectionResetError):
                pass
            now = time.monotonic()
            if self.app:
                while done < len(script) and now - self.app[2] >= script[done][0]:
                    script[done][1]()
                    done += 1
            if now >= next_ask:
                # VRChat asks again from time to time; the app has to answer.
                next_ask = now + 6.0
                self.ask()
        self.announce(ttl=0)
        self.http.shutdown()

    def on_mdns(self, wire):
        try:
            message = dns.message.from_wire(wire, one_rr_per_rrset=True)
        except Exception as problem:  # noqa: BLE001
            note(f"ERROR: mDNS message unreadable for dnspython: {problem}")
            self.rejected += 1
            return
        if not message.flags & dns.flags.QR:
            # Own queries come back through the group: they are not the app's.
            if wire in self.own_queries and self.own_pending > 0 and time.monotonic() - self.queried_at < 0.5:
                self.own_pending -= 1
                return
            asked = [q.name.to_text(omit_final_dot=True) for q in message.question]
            if any(name in (SERVICE_OSC, SERVICE_JSON) for name in asked):
                self.app_queries += 1
                self.announce()
            return
        if not self.discovery_rule(message):
            return
        # Is it the response to a query? Only the queries made when the app had
        # already finished with the startup announcements count.
        asked_late = self.first_seen and self.queried_at - self.first_seen > 4.0
        if asked_late and time.monotonic() - self.queried_at < 1.0:
            self.responses_after_query += 1

    def report(self):
        link = [values for _, address, values in self.received if address == PREFIX + "Link"]
        sensor = [values[0] for _, address, values in self.received if address == PREFIX + "SensorAuto" and values]
        pages = [values for _, address, values in self.received if address == PREFIX + "Page"]
        info = self.host_info or {}
        json_known = bool(self.accepted.get(SERVICE_JSON)) or any(s == SERVICE_JSON for s, _ in self.removed)
        osc_known = bool(self.accepted.get(SERVICE_OSC)) or any(s == SERVICE_OSC for s, _ in self.removed)
        osc_ports = {port for _, port in self.accepted.get(SERVICE_OSC, {}).values()}
        checks = [
            ("no mDNS message was rejected", self.rejected == 0),
            ("the app's OSCQuery service passed the discovery rule", json_known),
            ("the app's OSC service passed the discovery rule", osc_known),
            ("HOST_INFO carries NAME, OSC_IP, OSC_PORT and OSC_TRANSPORT", all(k in info for k in ("NAME", "OSC_IP", "OSC_PORT", "OSC_TRANSPORT")) and info.get("OSC_IP") == LOOPBACK and info.get("OSC_TRANSPORT") == "UDP"),
            ("the OSC port announced over mDNS matches the one in HOST_INFO", not osc_ports or osc_ports == {info.get("OSC_PORT")}),
            ("the tree offers /avatar", self.tree_has_avatar),
            ("the app answered a query for the service", self.responses_after_query > 0),
            ("the app requested the prop's values over HTTP", any(path.startswith(PREFIX.rstrip("/")) for path in self.http_requests)),
            ("the app sent VRCam/Link to the announced OSC port", any(values == [True] for values in link)),
            ("the app requested no page (the state read does not trigger a readout)", not any(values and values[0] > 0 for values in pages)),
        ]
        if self.args.expect_sensor is not None:
            checks.append((f"the app sent VRCam/SensorAuto = {self.args.expect_sensor}", self.args.expect_sensor in sensor))
        if self.args.expect_goodbye:
            gone = {service for service, _ in self.removed}
            checks.append(("the app announced the removal of its two services on exit", gone == {SERVICE_OSC, SERVICE_JSON}))
        failed = 0
        for text, passed in checks:
            failed += not passed
            note(("OK     " if passed else "FAIL   ") + text)
        note(
            f"summary: {len(checks) - failed} of {len(checks)} checks; {len(self.received)} OSC messages received, "
            f"{self.app_queries} queries from the app, HTTP requests {sorted(set(self.http_requests))}, SensorAuto received: {sorted(set(sensor))}"
        )
        return failed


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description="Simulated VRChat to test OSCQuery on loopback.")
    parser.add_argument("--mdns-port", type=int, required=True, help="test mDNS port (the same as VRCAM_MDNS_LOOPBACK)")
    parser.add_argument("--seconds", type=float, default=30.0)
    parser.add_argument("--menu-sensor", type=int, default=4, help="value of VRCam/Sensor that the tree reports")
    parser.add_argument("--expect-sensor", type=int, default=None, help="number expected in VRCam/SensorAuto")
    parser.add_argument("--expect-goodbye", action="store_true", help="the app closes before the simulator")
    args = parser.parse_args()
    if args.mdns_port == 5353:
        parser.error("5353 is the real mDNS port: the simulator only works on a test port")
    sim = Sim(args)
    sim.run()
    return 1 if sim.report() else 0


if __name__ == "__main__":
    sys.exit(main())
