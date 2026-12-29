#include "state.h"

#include <chrono>
#include <cmath>
#include <cstdarg>
#include <cstdio>

namespace puppet
{

namespace
{

const char *const kDeviceNames[ kDeviceCount ] = { "hmd", "left", "right" };
const char *const kScalarNames[ kScalarCount ] = { "trigger", "grip", "joyx", "joyy" };
const char *const kButtonNames[ kButtonCount ] = {
	"trigger_touch", "grip_touch",		"joystick_click", "joystick_touch", "primary_click",  "primary_touch",
	"secondary_click", "secondary_touch", "system_click",	"system_touch",	  "thumbrest_touch",
};

const size_t kMaxHaptics = 256;

Vec3 Lerp( const Vec3 &a, const Vec3 &b, double t )
{
	return { a.x + ( b.x - a.x ) * t, a.y + ( b.y - a.y ) * t, a.z + ( b.z - a.z ) * t };
}

Quat Normalize( const Quat &q )
{
	const double n = std::sqrt( q.w * q.w + q.x * q.x + q.y * q.y + q.z * q.z );
	if ( n < 1e-12 )
		return {};
	return { q.w / n, q.x / n, q.y / n, q.z / n };
}

Quat Slerp( const Quat &a, Quat b, double t )
{
	double cos_half = a.w * b.w + a.x * b.x + a.y * b.y + a.z * b.z;
	if ( cos_half < 0 )
	{
		// The other quaternion of the same rotation: the short way round.
		b = { -b.w, -b.x, -b.y, -b.z };
		cos_half = -cos_half;
	}
	if ( cos_half > 0.9995 )
	{
		return Normalize( { a.w + ( b.w - a.w ) * t, a.x + ( b.x - a.x ) * t, a.y + ( b.y - a.y ) * t, a.z + ( b.z - a.z ) * t } );
	}
	const double half = std::acos( cos_half );
	const double sin_half = std::sin( half );
	const double wa = std::sin( ( 1 - t ) * half ) / sin_half;
	const double wb = std::sin( t * half ) / sin_half;
	return { a.w * wa + b.w * wb, a.x * wa + b.x * wb, a.y * wa + b.y * wb, a.z * wa + b.z * wb };
}

void AppendF( std::string &out, const char *format, ... )
{
	char buffer[ 512 ];
	va_list args;
	va_start( args, format );
	vsnprintf( buffer, sizeof( buffer ), format, args );
	va_end( args );
	out += buffer;
}

} // namespace

double Now()
{
	static const auto start = std::chrono::steady_clock::now();
	return std::chrono::duration< double >( std::chrono::steady_clock::now() - start ).count();
}

const char *DeviceName( int device )
{
	return device >= 0 && device < kDeviceCount ? kDeviceNames[ device ] : "?";
}

const char *ScalarName( int scalar )
{
	return scalar >= 0 && scalar < kScalarCount ? kScalarNames[ scalar ] : "?";
}

const char *ButtonName( int button )
{
	return button >= 0 && button < kButtonCount ? kButtonNames[ button ] : "?";
}

int DeviceFromName( const std::string &name )
{
	for ( int i = 0; i < kDeviceCount; i++ )
		if ( name == kDeviceNames[ i ] )
			return i;
	return -1;
}

int ScalarFromName( const std::string &name )
{
	for ( int i = 0; i < kScalarCount; i++ )
		if ( name == kScalarNames[ i ] )
			return i;
	return -1;
}

int ButtonFromName( const std::string &name )
{
	for ( int i = 0; i < kButtonCount; i++ )
		if ( name == kButtonNames[ i ] )
			return i;
	// The letters printed on the controllers.
	if ( name == "a_click" || name == "x_click" )
		return kPrimaryClick;
	if ( name == "a_touch" || name == "x_touch" )
		return kPrimaryTouch;
	if ( name == "b_click" || name == "y_click" )
		return kSecondaryClick;
	if ( name == "b_touch" || name == "y_touch" )
		return kSecondaryTouch;
	return -1;
}

State::State()
{
	// A person standing still with the arms half raised: eyes at 1.6 m,
	// looking down -Z, one hand at each side in front of the chest.
	const Vec3 start[ kDeviceCount ] = { { 0, 1.6, 0 }, { -0.2, 1.15, -0.3 }, { 0.2, 1.15, -0.3 } };
	for ( int i = 0; i < kDeviceCount; i++ )
	{
		motion_[ i ].from_position = motion_[ i ].to_position = start[ i ];
	}
}

void State::SetPose( int device, const Vec3 &position, const Quat &rotation, double duration_seconds )
{
	const double now = Now();
	std::lock_guard< std::mutex > lock( mutex_ );
	Motion &m = motion_[ device ];
	const PoseSample current = SampleLocked( device, now );
	m.to_position = position;
	m.to_rotation = Normalize( rotation );
	if ( duration_seconds > 0 )
	{
		m.from_position = current.position;
		m.from_rotation = current.rotation;
		m.duration = duration_seconds;
	}
	else
	{
		m.from_position = m.to_position;
		m.from_rotation = m.to_rotation;
		m.duration = 0;
	}
	m.start = now;
}

void State::SetTracking( int device, bool tracking )
{
	std::lock_guard< std::mutex > lock( mutex_ );
	motion_[ device ].tracking = tracking;
}

PoseSample State::Sample( int device, double now ) const
{
	std::lock_guard< std::mutex > lock( mutex_ );
	return SampleLocked( device, now );
}

PoseSample State::SampleLocked( int device, double now ) const
{
	const Motion &m = motion_[ device ];
	PoseSample sample;
	sample.tracking = m.tracking;

	double u = 1;
	if ( m.duration > 0 )
	{
		u = ( now - m.start ) / m.duration;
		if ( u < 0 )
			u = 0;
		if ( u > 1 )
			u = 1;
	}
	// Smoothstep: starts and ends at rest.
	const double s = u * u * ( 3 - 2 * u );
	sample.position = Lerp( m.from_position, m.to_position, s );
	sample.rotation = Slerp( m.from_rotation, m.to_rotation, s );
	if ( m.duration > 0 && u < 1 )
	{
		const double ds = 6 * u * ( 1 - u ) / m.duration;
		sample.velocity = { ( m.to_position.x - m.from_position.x ) * ds, ( m.to_position.y - m.from_position.y ) * ds, ( m.to_position.z - m.from_position.z ) * ds };
		sample.moving = true;
	}
	return sample;
}

void State::SetScalar( int hand, int scalar, float value )
{
	std::lock_guard< std::mutex > lock( mutex_ );
	if ( input_[ hand ].scalar[ scalar ] != value )
	{
		input_[ hand ].scalar[ scalar ] = value;
		input_revision_[ hand ]++;
	}
}

void State::SetButton( int hand, int button, bool value )
{
	std::lock_guard< std::mutex > lock( mutex_ );
	if ( input_[ hand ].button[ button ] != value )
	{
		input_[ hand ].button[ button ] = value;
		input_revision_[ hand ]++;
	}
}

void State::Release( int hand )
{
	std::lock_guard< std::mutex > lock( mutex_ );
	input_[ hand ] = ControllerInput{};
	input_revision_[ hand ]++;
}

ControllerInput State::Input( int hand ) const
{
	std::lock_guard< std::mutex > lock( mutex_ );
	return input_[ hand ];
}

uint64_t State::InputRevision( int hand ) const
{
	std::lock_guard< std::mutex > lock( mutex_ );
	return input_revision_[ hand ];
}

void State::SetDeviceIndex( int device, int32_t index )
{
	std::lock_guard< std::mutex > lock( mutex_ );
	device_index_[ device ] = index;
}

int32_t State::DeviceIndex( int device ) const
{
	std::lock_guard< std::mutex > lock( mutex_ );
	return device_index_[ device ];
}

void State::AddHaptic( const HapticEvent &event )
{
	std::lock_guard< std::mutex > lock( mutex_ );
	haptics_.push_back( event );
	while ( haptics_.size() > kMaxHaptics )
		haptics_.pop_front();
	haptic_count_[ event.hand ]++;
}

std::string State::HapticsJson( bool clear )
{
	std::lock_guard< std::mutex > lock( mutex_ );
	std::string out = "{\"now\":";
	AppendF( out, "%.3f,\"events\":[", Now() );
	// Newest last; a datagram holds them all, about 90 bytes each.
	bool first = true;
	for ( const HapticEvent &e : haptics_ )
	{
		AppendF( out, "%s{\"hand\":\"%s\",\"time\":%.3f,\"duration\":%.4f,\"frequency\":%.2f,\"amplitude\":%.3f}", first ? "" : ",", DeviceName( e.hand ), e.time, e.duration,
			e.frequency, e.amplitude );
		first = false;
	}
	out += "]}";
	if ( clear )
		haptics_.clear();
	return out;
}

void State::Touch( double now )
{
	std::lock_guard< std::mutex > lock( mutex_ );
	last_command_ = now;
}

void State::Watchdog( double now, double timeout_seconds )
{
	std::lock_guard< std::mutex > lock( mutex_ );
	if ( timeout_seconds <= 0 || now - last_command_ < timeout_seconds )
		return;
	for ( int hand = kLeft; hand <= kRight; hand++ )
	{
		ControllerInput &in = input_[ hand ];
		if ( in.scalar[ kJoyX ] != 0 || in.scalar[ kJoyY ] != 0 )
		{
			in.scalar[ kJoyX ] = 0;
			in.scalar[ kJoyY ] = 0;
			input_revision_[ hand ]++;
			watchdog_trips_++;
		}
	}
}

std::string State::Json( double now ) const
{
	std::lock_guard< std::mutex > lock( mutex_ );
	std::string out;
	AppendF( out, "{\"driver\":\"vrpuppet\",\"protocol\":%d,\"time\":%.3f,\"idle\":%.3f,\"watchdog_trips\":%llu,\"devices\":{", kProtocolVersion, now, now - last_command_,
		(unsigned long long)watchdog_trips_ );
	for ( int i = 0; i < kDeviceCount; i++ )
	{
		const PoseSample s = SampleLocked( i, now );
		AppendF( out, "%s\"%s\":{\"index\":%d,\"tracking\":%s,\"moving\":%s,\"position\":[%.4f,%.4f,%.4f],\"rotation\":[%.5f,%.5f,%.5f,%.5f]", i ? "," : "", DeviceName( i ),
			device_index_[ i ], s.tracking ? "true" : "false", s.moving ? "true" : "false", s.position.x, s.position.y, s.position.z, s.rotation.w, s.rotation.x, s.rotation.y,
			s.rotation.z );
		if ( i != kHmd )
		{
			out += ",\"input\":{";
			for ( int k = 0; k < kScalarCount; k++ )
				AppendF( out, "%s\"%s\":%.3f", k ? "," : "", ScalarName( k ), input_[ i ].scalar[ k ] );
			for ( int k = 0; k < kButtonCount; k++ )
				AppendF( out, ",\"%s\":%s", ButtonName( k ), input_[ i ].button[ k ] ? "true" : "false" );
			AppendF( out, "},\"haptics\":%llu", (unsigned long long)haptic_count_[ i ] );
		}
		out += "}";
	}
	out += "}}";
	return out;
}

} // namespace puppet
