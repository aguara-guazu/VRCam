// Checks the command parser, the motion maths and the socket without
// SteamVR. Prints one line per check and exits with 1 if any failed.
#include "command_server.h"
#include "state.h"

#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>

#include <chrono>
#include <cmath>
#include <cstdio>
#include <string>
#include <thread>

using namespace puppet;

static int g_failed = 0;

static void Check( bool ok, const char *what )
{
	printf( "%s  %s\n", ok ? "OK  " : "FAIL", what );
	if ( !ok )
		g_failed++;
}

static bool Near( double a, double b, double tolerance = 1e-6 )
{
	return std::fabs( a - b ) <= tolerance;
}

static std::string Ask( int port, const std::string &text )
{
	const SOCKET s = socket( AF_INET, SOCK_DGRAM, IPPROTO_UDP );
	DWORD timeout_ms = 2000;
	setsockopt( s, SOL_SOCKET, SO_RCVTIMEO, (const char *)&timeout_ms, sizeof( timeout_ms ) );
	sockaddr_in to{};
	to.sin_family = AF_INET;
	to.sin_port = htons( (u_short)port );
	to.sin_addr.s_addr = htonl( INADDR_LOOPBACK );
	sendto( s, text.data(), (int)text.size(), 0, (sockaddr *)&to, sizeof( to ) );
	char buffer[ 65536 ];
	const int received = recv( s, buffer, sizeof( buffer ), 0 );
	closesocket( s );
	return received > 0 ? std::string( buffer, (size_t)received ) : std::string( "<no answer>" );
}

int main()
{
	State state;
	CommandServer server( state, 39571 );

	// --- the parser -------------------------------------------------------
	Check( server.Handle( "ping" ).rfind( "pong vrpuppet 1 ", 0 ) == 0, "ping answers with the protocol version" );
	Check( server.Handle( "pose hmd 0 1.7 0 1 0 0 0" ) == "ok", "pose without a duration" );
	Check( server.Handle( "pose left 0 1 0 0 0 0 0" ).rfind( "err", 0 ) == 0, "a zero quaternion is refused" );
	Check( server.Handle( "pose left 0 1" ).rfind( "err", 0 ) == 0, "a short pose is refused" );
	Check( server.Handle( "pose chair 0 1 0 1 0 0 0" ).rfind( "err", 0 ) == 0, "an unknown device is refused" );
	Check( server.Handle( "pose left 0 900 0 1 0 0 0" ).rfind( "err", 0 ) == 0, "a pose 900 m up is refused" );
	Check( server.Handle( "pose left nan 1 0 1 0 0 0" ).rfind( "err", 0 ) == 0, "a pose that is not a number is refused" );
	Check( server.Handle( "axis hmd trigger 1" ).rfind( "err", 0 ) == 0, "the headset has no trigger" );
	Check( server.Handle( "axis right trigger 3" ) == "ok" && Near( state.Input( kRight ).scalar[ kTrigger ], 1.0 ), "a trigger above 1 is clamped" );
	Check( server.Handle( "axis left joyx -3" ) == "ok" && Near( state.Input( kLeft ).scalar[ kJoyX ], -1.0 ), "a stick below -1 is clamped" );
	Check( server.Handle( "axis left trigger -1" ) == "ok" && Near( state.Input( kLeft ).scalar[ kTrigger ], 0.0 ), "a trigger below 0 is clamped" );
	Check( server.Handle( "btn right a_click 1" ) == "ok" && state.Input( kRight ).button[ kPrimaryClick ], "a_click is the primary button" );
	Check( server.Handle( "btn left y_touch 1" ) == "ok" && state.Input( kLeft ).button[ kSecondaryTouch ], "y_touch is the secondary button" );
	Check( server.Handle( "btn left warp 1" ).rfind( "err", 0 ) == 0, "an unknown button is refused" );
	Check( server.Handle( "release right" ) == "ok" && !state.Input( kRight ).button[ kPrimaryClick ] && Near( state.Input( kRight ).scalar[ kTrigger ], 0 ),
		"release puts one hand at rest" );
	Check( state.Input( kLeft ).button[ kSecondaryTouch ], "and leaves the other hand alone" );
	Check( server.Handle( "release" ) == "ok" && !state.Input( kLeft ).button[ kSecondaryTouch ], "release without a hand is both" );
	Check( server.Handle( "fly" ).rfind( "err", 0 ) == 0, "an unknown command is refused" );

	// --- the motion -------------------------------------------------------
	server.Handle( "pose right 0 1 0 1 0 0 0" );
	const double t0 = Now();
	// Half a turn around Y and one meter to the right, in one second.
	server.Handle( "pose right 1 1 0 0 0 1 0 1000" );
	const PoseSample start = state.Sample( kRight, t0 );
	const PoseSample middle = state.Sample( kRight, t0 + 0.5 );
	const PoseSample end = state.Sample( kRight, t0 + 1.5 );
	Check( Near( start.position.x, 0, 1e-3 ), "a move starts where the device was" );
	Check( Near( middle.position.x, 0.5, 1e-3 ) && middle.moving, "is half way at half time" );
	Check( Near( middle.velocity.x, 1.5, 1e-2 ), "at its fastest there, 1.5 times the mean speed" );
	Check( Near( std::fabs( middle.rotation.w ), std::sqrt( 0.5 ), 1e-3 ) && Near( std::fabs( middle.rotation.y ), std::sqrt( 0.5 ), 1e-3 ),
		"with a quarter turn done" );
	Check( Near( end.position.x, 1.0 ) && !end.moving && Near( end.velocity.x, 0 ), "and ends at rest on the target" );
	const double norm = std::sqrt( middle.rotation.w * middle.rotation.w + middle.rotation.x * middle.rotation.x + middle.rotation.y * middle.rotation.y +
		middle.rotation.z * middle.rotation.z );
	Check( Near( norm, 1.0, 1e-9 ), "the rotation on the way is a unit quaternion" );

	server.Handle( "pose left 0 1 0 2 0 0 0" );
	Check( Near( state.Sample( kLeft, Now() ).rotation.w, 1.0 ), "a quaternion that is not unit is normalized" );

	server.Handle( "track left 0" );
	Check( !state.Sample( kLeft, Now() ).tracking, "track 0 loses the tracking" );
	server.Handle( "track left 1" );
	Check( state.Sample( kLeft, Now() ).tracking, "track 1 gets it back" );

	// --- the dead man's switch --------------------------------------------
	server.Handle( "axis left joyy 1" );
	server.Handle( "axis right grip 1" );
	state.Touch( 100.0 );
	state.Watchdog( 101.0, 2.0 );
	Check( Near( state.Input( kLeft ).scalar[ kJoyY ], 1.0 ), "the stick holds while commands keep arriving" );
	state.Watchdog( 103.0, 2.0 );
	Check( Near( state.Input( kLeft ).scalar[ kJoyY ], 0.0 ), "and centers after two seconds of silence" );
	Check( Near( state.Input( kRight ).scalar[ kGrip ], 1.0 ), "the grip is not let go by the silence" );

	// --- the report -------------------------------------------------------
	const std::string json = server.Handle( "state" );
	Check( json.front() == '{' && json.back() == '}' && json.find( "\"left\"" ) != std::string::npos && json.find( "\"joyy\":0.000" ) != std::string::npos,
		"state is one JSON object with the inputs" );
	HapticEvent haptic;
	haptic.hand = kRight;
	haptic.duration = 0.05f;
	haptic.frequency = 160;
	haptic.amplitude = 0.8f;
	state.AddHaptic( haptic );
	Check( server.Handle( "haptics clear" ).find( "\"hand\":\"right\"" ) != std::string::npos, "haptics lists what the controller was asked to do" );
	Check( server.Handle( "haptics" ).find( "\"events\":[]" ) != std::string::npos, "and is empty after a clear" );

	// --- the socket -------------------------------------------------------
	const std::string problem = server.Start();
	Check( problem.empty(), "the server listens on 127.0.0.1" );
	if ( problem.empty() )
	{
		Check( Ask( 39571, "ping" ).rfind( "pong vrpuppet", 0 ) == 0, "a datagram gets its answer" );
		const std::string two = Ask( 39571, "axis left trigger 0.5\nbtn left trigger_touch 1\n" );
		Check( two == "ok\nok", "two commands in one datagram get two answers" );
		Check( Near( state.Input( kLeft ).scalar[ kTrigger ], 0.5 ) && state.Input( kLeft ).button[ kTriggerTouch ], "and both were applied" );

		CommandServer second( state, 39571 );
		Check( !second.Start().empty(), "a second server on the same port says it could not listen" );
		server.Stop();
	}

	printf( g_failed ? "\n%d check(s) FAILED\n" : "\nall checks passed\n", g_failed );
	return g_failed ? 1 : 0;
}
