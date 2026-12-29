// Shared state of the virtual headset and controllers.
//
// The command server writes it, the device thread reads it. Everything goes
// through one mutex: the amounts of data are tiny and the rates are low.
#pragma once

#include <cstdint>
#include <deque>
#include <mutex>
#include <string>

namespace puppet
{

constexpr int kProtocolVersion = 1;

struct Vec3
{
	double x = 0, y = 0, z = 0;
};

struct Quat
{
	double w = 1, x = 0, y = 0, z = 0;
};

enum Device
{
	kHmd = 0,
	kLeft = 1,
	kRight = 2,
	kDeviceCount = 3,
};

enum Scalar
{
	kTrigger = 0,
	kGrip,
	kJoyX,
	kJoyY,
	kScalarCount,
};

enum Button
{
	kTriggerTouch = 0,
	kGripTouch,
	kJoyClick,
	kJoyTouch,
	kPrimaryClick,	 // A on the right hand, X on the left
	kPrimaryTouch,
	kSecondaryClick, // B on the right hand, Y on the left
	kSecondaryTouch,
	kSystemClick,
	kSystemTouch,
	kThumbrestTouch,
	kButtonCount,
};

struct ControllerInput
{
	float scalar[ kScalarCount ] = {};
	bool button[ kButtonCount ] = {};
};

// Where a device is at one instant.
struct PoseSample
{
	Vec3 position;
	Vec3 velocity; // meters per second
	Quat rotation;
	bool tracking = true;
	bool moving = false;
};

struct HapticEvent
{
	int hand = 0; // kLeft or kRight
	double time = 0;
	float duration = 0;
	float frequency = 0;
	float amplitude = 0;
};

// Seconds on a steady clock since the driver was loaded.
double Now();

const char *DeviceName( int device );
const char *ScalarName( int scalar );
const char *ButtonName( int button );

// Each returns -1 when the name is not known. `hand` is needed for the
// buttons because a/b and x/y are the same two buttons on each hand.
int DeviceFromName( const std::string &name );
int ScalarFromName( const std::string &name );
int ButtonFromName( const std::string &name );

class State
{
public:
	State();

	// Moves a device to a pose. With a duration the device eases from where
	// it is now; with zero it jumps.
	void SetPose( int device, const Vec3 &position, const Quat &rotation, double duration_seconds );
	void SetTracking( int device, bool tracking );
	PoseSample Sample( int device, double now ) const;

	void SetScalar( int hand, int scalar, float value );
	void SetButton( int hand, int button, bool value );
	void Release( int hand ); // every input of that hand back to rest
	ControllerInput Input( int hand ) const;
	uint64_t InputRevision( int hand ) const;

	void SetDeviceIndex( int device, int32_t index ); // -1 when not active
	int32_t DeviceIndex( int device ) const;

	void AddHaptic( const HapticEvent &event );
	std::string HapticsJson( bool clear );

	// A command arrived: restarts the clock of the dead man's switch.
	void Touch( double now );
	// Centers both sticks when no command arrived for `timeout_seconds`, so
	// that the avatar does not keep walking if the client dies.
	void Watchdog( double now, double timeout_seconds );

	std::string Json( double now ) const;

private:
	struct Motion
	{
		Vec3 from_position, to_position;
		Quat from_rotation, to_rotation;
		double start = 0;
		double duration = 0;
		bool tracking = true;
	};

	PoseSample SampleLocked( int device, double now ) const;

	mutable std::mutex mutex_;
	Motion motion_[ kDeviceCount ];
	ControllerInput input_[ kDeviceCount ];
	uint64_t input_revision_[ kDeviceCount ] = {};
	int32_t device_index_[ kDeviceCount ] = { -1, -1, -1 };
	std::deque< HapticEvent > haptics_;
	uint64_t haptic_count_[ kDeviceCount ] = {};
	double last_command_ = 0;
	uint64_t watchdog_trips_ = 0;
};

} // namespace puppet
