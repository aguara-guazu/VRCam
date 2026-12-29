"""The same tools from a terminal, to try them without an MCP client.

    vrpuppet status
    vrpuppet pose '{"right": {"x": 0.1, "y": -0.1, "z": 0.4}, "seconds": 1}'
    vrpuppet screenshot '{"source": "vrchat"}' --out shot.jpg
    vrpuppet raw "ping" "state"
    vrpuppet monitor
"""

from __future__ import annotations

import argparse
import json
import sys

from . import monitor, tools
from .driver import DriverRefused, DriverUnavailable

COMMANDS = {
    "status": tools.status,
    "emulation": tools.emulation,
    "steamvr": tools.steamvr_control,
    "vrchat": tools.vrchat_control,
    "pose": tools.pose,
    "input": tools.controller_input,
    "gesture": tools.gesture,
    "walk": tools.walk,
    "haptics": tools.haptics,
    "events": tools.osc_events,
    "params": tools.avatar_parameters,
    "osc": tools.osc_send,
    "logs": tools.logs,
    "monitor": monitor.run,
    "monitor-stop": monitor.request_stop,
    "monitor-status": monitor.status,
}


def main() -> None:
    parser = argparse.ArgumentParser(prog="vrpuppet", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=[*COMMANDS, "screenshot", "raw"])
    parser.add_argument("arguments", nargs="*", help="one JSON object with the arguments of the tool; for raw, driver command lines")
    parser.add_argument("--out", default="vrpuppet-screenshot.jpg", help="where screenshot writes the picture")
    options = parser.parse_args()
    # Avatar and world names are in any script; the console of Windows is not.
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", errors="replace")

    try:
        if options.command == "raw":
            for answer in tools.driver.ask(*options.arguments):
                print(answer)
            return
        arguments = json.loads(options.arguments[0]) if options.arguments else {}
        if options.command == "screenshot":
            data, info = tools.screenshot(**arguments)
            with open(options.out, "wb") as handle:
                handle.write(data)
            info["file"] = options.out
            print(json.dumps(info, indent=1))
            return
        print(json.dumps(COMMANDS[options.command](**arguments), indent=1, ensure_ascii=False))
    except (tools.ToolError, monitor.MonitorError, DriverUnavailable, DriverRefused) as error:
        print(f"error: {error}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
