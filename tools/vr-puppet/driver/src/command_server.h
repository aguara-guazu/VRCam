// Receives the commands that move the virtual devices.
//
// One UDP socket bound to 127.0.0.1: nothing outside this machine can reach
// it. A datagram carries one command per line and gets one datagram back,
// with one answer per line.
//
//   ping                                   pong vrpuppet <protocol> <time>
//   pose <device> x y z qw qx qy qz [ms]   ok        device: hmd | left | right
//   track <device> 0|1                     ok
//   axis <hand> <name> <value>             ok        name: trigger | grip | joyx | joyy
//   btn <hand> <name> 0|1                  ok        name: see ButtonFromName
//   release [left|right|all]               ok
//   state                                  one line of JSON
//   haptics [clear]                        one line of JSON
//
// Positions are meters in the raw tracking space of the driver, which the
// driver declares equal to the standing space: +X right, +Y up, -Z forward,
// floor at Y = 0.
#pragma once

#include "state.h"

#include <atomic>
#include <string>
#include <thread>

namespace puppet
{

class CommandServer
{
public:
	CommandServer( State &state, int port );
	~CommandServer();

	// Returns an empty string when the socket is listening, or what failed.
	std::string Start();
	void Stop();

	// Runs one command line and returns its answer. Public for the test.
	std::string Handle( const std::string &line );

private:
	void Run();

	State &state_;
	int port_;
	std::atomic< bool > running_{ false };
	std::thread thread_;
	uintptr_t socket_ = ~uintptr_t( 0 );
};

} // namespace puppet
