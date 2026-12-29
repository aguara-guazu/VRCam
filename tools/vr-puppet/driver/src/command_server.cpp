#include "command_server.h"

#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>

#include <cmath>
#include <sstream>
#include <vector>

namespace puppet
{

namespace
{

// Farther than this from the origin is a mistake of the client, not a pose.
const double kMaxDistance = 50.0;
// Longest move, so a typo cannot leave a hand travelling for an hour.
const double kMaxDurationMs = 60000.0;

bool AllFinite( const double *values, int count )
{
	for ( int i = 0; i < count; i++ )
		if ( !std::isfinite( values[ i ] ) )
			return false;
	return true;
}

int HandFromName( const std::string &name )
{
	const int device = DeviceFromName( name );
	return device == kLeft || device == kRight ? device : -1;
}

} // namespace

CommandServer::CommandServer( State &state, int port )
	: state_( state )
	, port_( port )
{
}

CommandServer::~CommandServer()
{
	Stop();
}

std::string CommandServer::Start()
{
	WSADATA data;
	if ( WSAStartup( MAKEWORD( 2, 2 ), &data ) != 0 )
		return "WSAStartup failed";

	const SOCKET s = socket( AF_INET, SOCK_DGRAM, IPPROTO_UDP );
	if ( s == INVALID_SOCKET )
		return "socket() failed: " + std::to_string( WSAGetLastError() );

	sockaddr_in address{};
	address.sin_family = AF_INET;
	address.sin_port = htons( (u_short)port_ );
	address.sin_addr.s_addr = htonl( INADDR_LOOPBACK );
	if ( bind( s, (sockaddr *)&address, sizeof( address ) ) == SOCKET_ERROR )
	{
		const int error = WSAGetLastError();
		closesocket( s );
		return "bind(127.0.0.1:" + std::to_string( port_ ) + ") failed: " + std::to_string( error );
	}

	// So the thread notices Stop() without a wake-up datagram.
	DWORD timeout_ms = 200;
	setsockopt( s, SOL_SOCKET, SO_RCVTIMEO, (const char *)&timeout_ms, sizeof( timeout_ms ) );

	socket_ = s;
	running_ = true;
	thread_ = std::thread( &CommandServer::Run, this );
	return "";
}

void CommandServer::Stop()
{
	if ( running_.exchange( false ) )
	{
		if ( thread_.joinable() )
			thread_.join();
		closesocket( (SOCKET)socket_ );
		socket_ = ~uintptr_t( 0 );
		WSACleanup();
	}
}

void CommandServer::Run()
{
	std::vector< char > buffer( 65536 );
	while ( running_ )
	{
		sockaddr_in from{};
		int from_size = sizeof( from );
		const int received = recvfrom( (SOCKET)socket_, buffer.data(), (int)buffer.size(), 0, (sockaddr *)&from, &from_size );
		if ( received <= 0 )
			continue; // the timeout, or a datagram that could not be read

		state_.Touch( Now() );

		std::string reply;
		std::istringstream lines( std::string( buffer.data(), (size_t)received ) );
		std::string line;
		while ( std::getline( lines, line ) )
		{
			if ( !line.empty() && line.back() == '\r' )
				line.pop_back();
			if ( line.empty() )
				continue;
			if ( !reply.empty() )
				reply += '\n';
			reply += Handle( line );
		}
		if ( reply.empty() )
			reply = "err empty";
		sendto( (SOCKET)socket_, reply.data(), (int)reply.size(), 0, (sockaddr *)&from, from_size );
	}
}

std::string CommandServer::Handle( const std::string &line )
{
	std::istringstream in( line );
	std::string command;
	in >> command;

	if ( command == "ping" )
	{
		char out[ 64 ];
		snprintf( out, sizeof( out ), "pong vrpuppet %d %.3f", kProtocolVersion, Now() );
		return out;
	}

	if ( command == "state" )
		return state_.Json( Now() );

	if ( command == "haptics" )
	{
		std::string option;
		in >> option;
		return state_.HapticsJson( option == "clear" );
	}

	if ( command == "pose" )
	{
		std::string name;
		double v[ 7 ];
		in >> name;
		for ( double &value : v )
			in >> value;
		if ( in.fail() )
			return "err pose needs: device x y z qw qx qy qz [ms]";
		double duration_ms = 0;
		if ( !( in >> duration_ms ) )
			duration_ms = 0;

		const int device = DeviceFromName( name );
		if ( device < 0 )
			return "err unknown device " + name;
		if ( !AllFinite( v, 7 ) || !std::isfinite( duration_ms ) )
			return "err not a number";
		if ( std::fabs( v[ 0 ] ) > kMaxDistance || std::fabs( v[ 1 ] ) > kMaxDistance || std::fabs( v[ 2 ] ) > kMaxDistance )
			return "err position out of range";
		const double norm = std::sqrt( v[ 3 ] * v[ 3 ] + v[ 4 ] * v[ 4 ] + v[ 5 ] * v[ 5 ] + v[ 6 ] * v[ 6 ] );
		if ( norm < 1e-6 )
			return "err zero quaternion";
		if ( duration_ms < 0 || duration_ms > kMaxDurationMs )
			return "err duration out of range";

		state_.SetPose( device, { v[ 0 ], v[ 1 ], v[ 2 ] }, { v[ 3 ], v[ 4 ], v[ 5 ], v[ 6 ] }, duration_ms / 1000.0 );
		return "ok";
	}

	if ( command == "track" )
	{
		std::string name;
		int on = 0;
		in >> name >> on;
		if ( in.fail() )
			return "err track needs: device 0|1";
		const int device = DeviceFromName( name );
		if ( device < 0 )
			return "err unknown device " + name;
		state_.SetTracking( device, on != 0 );
		return "ok";
	}

	if ( command == "axis" )
	{
		std::string hand_name, axis_name;
		double value = 0;
		in >> hand_name >> axis_name >> value;
		if ( in.fail() )
			return "err axis needs: hand name value";
		const int hand = HandFromName( hand_name );
		if ( hand < 0 )
			return "err unknown hand " + hand_name;
		const int scalar = ScalarFromName( axis_name );
		if ( scalar < 0 )
			return "err unknown axis " + axis_name;
		if ( !std::isfinite( value ) )
			return "err not a number";
		const double low = ( scalar == kJoyX || scalar == kJoyY ) ? -1.0 : 0.0;
		if ( value < low )
			value = low;
		if ( value > 1.0 )
			value = 1.0;
		state_.SetScalar( hand, scalar, (float)value );
		return "ok";
	}

	if ( command == "btn" )
	{
		std::string hand_name, button_name;
		int on = 0;
		in >> hand_name >> button_name >> on;
		if ( in.fail() )
			return "err btn needs: hand name 0|1";
		const int hand = HandFromName( hand_name );
		if ( hand < 0 )
			return "err unknown hand " + hand_name;
		const int button = ButtonFromName( button_name );
		if ( button < 0 )
			return "err unknown button " + button_name;
		state_.SetButton( hand, button, on != 0 );
		return "ok";
	}

	if ( command == "release" )
	{
		std::string which;
		if ( !( in >> which ) )
			which = "all";
		if ( which == "all" )
		{
			state_.Release( kLeft );
			state_.Release( kRight );
			return "ok";
		}
		const int hand = HandFromName( which );
		if ( hand < 0 )
			return "err unknown hand " + which;
		state_.Release( hand );
		return "ok";
	}

	return "err unknown command " + command;
}

} // namespace puppet
