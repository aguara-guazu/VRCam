#include "devices.h"

#include "hand_simulation.h"
#include "log.h"

#include <cmath>
#include <cstring>

namespace puppet
{

namespace
{

// Any number that is neither 0 (invalid) nor 1 (reserved for Oculus).
const uint64_t kUniverseId = 39570;

// The room the driver declares: 2 m x 2 m around the origin, with the floor
// at Y = 0 of the raw space, so the poses the client sends are already in
// the standing space and SteamVR never asks for a room setup.
const char *const kChaperoneJson = R"({
  "jsonid": "chaperone_info",
  "version": 5,
  "time": "2026-12-24T00:00:00Z",
  "universes": [
    {
      "universeID": "39570",
      "time": "2026-12-24T00:00:00Z",
      "collision_bounds": [
        [[-1.0, 0.0, -1.0], [-1.0, 2.43, -1.0], [-1.0, 2.43, 1.0], [-1.0, 0.0, 1.0]],
        [[-1.0, 0.0, 1.0], [-1.0, 2.43, 1.0], [1.0, 2.43, 1.0], [1.0, 0.0, 1.0]],
        [[1.0, 0.0, 1.0], [1.0, 2.43, 1.0], [1.0, 2.43, -1.0], [1.0, 0.0, -1.0]],
        [[1.0, 0.0, -1.0], [1.0, 2.43, -1.0], [-1.0, 2.43, -1.0], [-1.0, 0.0, -1.0]]
      ],
      "play_area": [2.0, 2.0],
      "seated": { "translation": [0.0, 0.0, 0.0], "yaw": 0.0 },
      "standing": { "translation": [0.0, 0.0, 0.0], "yaw": 0.0 }
    }
  ]
})";

const double kPi = 3.14159265358979323846;

// How often the skeleton is sent again when nothing changed.
const double kSkeletonPeriod = 0.25;

} // namespace

vr::DriverPose_t MakePose( const PoseSample &sample )
{
	vr::DriverPose_t pose = { 0 };
	pose.qWorldFromDriverRotation.w = 1;
	pose.qDriverFromHeadRotation.w = 1;

	pose.vecPosition[ 0 ] = sample.position.x;
	pose.vecPosition[ 1 ] = sample.position.y;
	pose.vecPosition[ 2 ] = sample.position.z;
	pose.vecVelocity[ 0 ] = sample.velocity.x;
	pose.vecVelocity[ 1 ] = sample.velocity.y;
	pose.vecVelocity[ 2 ] = sample.velocity.z;
	pose.qRotation = { sample.rotation.w, sample.rotation.x, sample.rotation.y, sample.rotation.z };

	pose.poseIsValid = sample.tracking;
	pose.deviceIsConnected = true;
	pose.result = sample.tracking ? vr::TrackingResult_Running_OK : vr::TrackingResult_Running_OutOfRange;
	// The pose is the head (or the controller) itself, not a sensor on it.
	pose.shouldApplyHeadModel = false;
	return pose;
}

// ---------------------------------------------------------------------------
// Headset
// ---------------------------------------------------------------------------

HmdDevice::HmdDevice( State &state, const HmdConfig &config )
	: state_( state )
	, config_( config )
{
}

vr::EVRInitError HmdDevice::Activate( uint32_t object_id )
{
	index_ = object_id;
	const vr::PropertyContainerHandle_t container = vr::VRProperties()->TrackedDeviceToPropertyContainer( object_id );
	auto *props = vr::VRProperties();

	props->SetStringProperty( container, vr::Prop_ModelNumber_String, "VRPuppet HMD" );
	props->SetStringProperty( container, vr::Prop_ManufacturerName_String, "VRPuppet" );
	props->SetStringProperty( container, vr::Prop_TrackingSystemName_String, "vrpuppet" );
	props->SetStringProperty( container, vr::Prop_SerialNumber_String, SerialNumber() );

	props->SetFloatProperty( container, vr::Prop_UserIpdMeters_Float, config_.ipd_meters );
	props->SetFloatProperty( container, vr::Prop_UserHeadToEyeDepthMeters_Float, 0.f );
	// vrcompositor does not start without a refresh rate.
	props->SetFloatProperty( container, vr::Prop_DisplayFrequency_Float, config_.display_frequency );
	props->SetFloatProperty( container, vr::Prop_SecondsFromVsyncToPhotons_Float, 0.011f );

	// A window on the desktop, not a display of its own: these two avoid the
	// "not fullscreen" warnings of vrmonitor.
	props->SetBoolProperty( container, vr::Prop_IsOnDesktop_Bool, false );
	props->SetBoolProperty( container, vr::Prop_DisplayDebugMode_Bool, true );

	props->SetUint64Property( container, vr::Prop_CurrentUniverseId_Uint64, kUniverseId );
	props->SetStringProperty( container, vr::Prop_DriverProvidedChaperoneJson_String, kChaperoneJson );

	// A headset that never moves and has no proximity sensor is taken for one
	// left on a table, and applications show the wearer as away. The sensor
	// says it is always worn.
	props->SetBoolProperty( container, vr::Prop_ContainsProximitySensor_Bool, true );
	vr::VRDriverInput()->CreateBooleanComponent( container, "/proximity", &proximity_ );
	vr::VRDriverInput()->UpdateBooleanComponent( proximity_, true, 0 );

	state_.SetDeviceIndex( kHmd, (int32_t)object_id );
	Log( "headset active as device %u, %dx%d per eye, window %dx%d at %d,%d", object_id, config_.render_width, config_.render_height, config_.window_width,
		config_.window_height, config_.window_x, config_.window_y );
	return vr::VRInitError_None;
}

void HmdDevice::Deactivate()
{
	index_ = vr::k_unTrackedDeviceIndexInvalid;
	state_.SetDeviceIndex( kHmd, -1 );
}

void HmdDevice::EnterStandby() {}

void *HmdDevice::GetComponent( const char *component_name_and_version )
{
	if ( strcmp( component_name_and_version, vr::IVRDisplayComponent_Version ) == 0 )
		return static_cast< vr::IVRDisplayComponent * >( this );
	return nullptr;
}

void HmdDevice::DebugRequest( const char *, char *response, uint32_t response_size )
{
	if ( response_size >= 1 )
		response[ 0 ] = 0;
}

vr::DriverPose_t HmdDevice::GetPose()
{
	return MakePose( state_.Sample( kHmd, Now() ) );
}

void HmdDevice::Update( double now )
{
	const uint32_t index = index_;
	if ( index == vr::k_unTrackedDeviceIndexInvalid )
		return;
	vr::VRServerDriverHost()->TrackedDevicePoseUpdated( index, MakePose( state_.Sample( kHmd, now ) ), sizeof( vr::DriverPose_t ) );
}

void HmdDevice::GetWindowBounds( int32_t *x, int32_t *y, uint32_t *width, uint32_t *height )
{
	*x = config_.window_x;
	*y = config_.window_y;
	*width = (uint32_t)config_.window_width;
	*height = (uint32_t)config_.window_height;
}

bool HmdDevice::IsDisplayOnDesktop()
{
	return true;
}

bool HmdDevice::IsDisplayRealDisplay()
{
	return false;
}

void HmdDevice::GetRecommendedRenderTargetSize( uint32_t *width, uint32_t *height )
{
	*width = (uint32_t)config_.render_width;
	*height = (uint32_t)config_.render_height;
}

void HmdDevice::GetEyeOutputViewport( vr::EVREye eye, uint32_t *x, uint32_t *y, uint32_t *width, uint32_t *height )
{
	// Each eye takes half of the window, side by side.
	*y = 0;
	*width = (uint32_t)config_.window_width / 2;
	*height = (uint32_t)config_.window_height;
	*x = eye == vr::Eye_Left ? 0 : (uint32_t)config_.window_width / 2;
}

void HmdDevice::GetProjectionRaw( vr::EVREye, float *left, float *right, float *top, float *bottom )
{
	// Tangents of the half angles, the same for both eyes.
	const float h = (float)std::tan( config_.fov_horizontal_degrees * 0.5 * kPi / 180.0 );
	const float v = (float)std::tan( config_.fov_vertical_degrees * 0.5 * kPi / 180.0 );
	*left = -h;
	*right = h;
	*top = -v;
	*bottom = v;
}

vr::DistortionCoordinates_t HmdDevice::ComputeDistortion( vr::EVREye, float u, float v )
{
	// No lenses, no distortion.
	vr::DistortionCoordinates_t c{};
	c.rfRed[ 0 ] = c.rfGreen[ 0 ] = c.rfBlue[ 0 ] = u;
	c.rfRed[ 1 ] = c.rfGreen[ 1 ] = c.rfBlue[ 1 ] = v;
	return c;
}

bool HmdDevice::ComputeInverseDistortion( vr::HmdVector2_t *, vr::EVREye, uint32_t, float, float )
{
	// SteamVR works it out from ComputeDistortion.
	return false;
}

// ---------------------------------------------------------------------------
// Controller
// ---------------------------------------------------------------------------

ControllerDevice::ControllerDevice( State &state, int hand )
	: state_( state )
	, hand_( hand )
	, serial_( hand == kLeft ? "VRPUPPET_Controller_Left" : "VRPUPPET_Controller_Right" )
{
}

vr::EVRInitError ControllerDevice::Activate( uint32_t object_id )
{
	const bool left = hand_ == kLeft;
	const vr::PropertyContainerHandle_t container = vr::VRProperties()->TrackedDeviceToPropertyContainer( object_id );
	auto *props = vr::VRProperties();

	// What the oculus driver of SteamVR says of a Touch Plus controller,
	// except the serial number. An application picks its bindings by the
	// controller type, and the profile is the one SteamVR ships.
	props->SetStringProperty( container, vr::Prop_TrackingSystemName_String, "oculus" );
	props->SetStringProperty( container, vr::Prop_ManufacturerName_String, "Oculus" );
	props->SetStringProperty( container, vr::Prop_ModelNumber_String, left ? "VRPuppet Touch (Left Controller)" : "VRPuppet Touch (Right Controller)" );
	props->SetStringProperty( container, vr::Prop_SerialNumber_String, serial_.c_str() );
	props->SetStringProperty( container, vr::Prop_RenderModelName_String, left ? "oculus_quest_plus_controller_left" : "oculus_quest_plus_controller_right" );
	props->SetStringProperty( container, vr::Prop_RegisteredDeviceType_String, left ? "vrpuppet/VRPUPPET_Controller_Left" : "vrpuppet/VRPUPPET_Controller_Right" );
	props->SetStringProperty( container, vr::Prop_ControllerType_String, "oculus_touch" );
	props->SetStringProperty( container, vr::Prop_InputProfilePath_String, "{oculus}/input/touch_profile.json" );
	props->SetInt32Property( container, vr::Prop_ControllerRoleHint_Int32, left ? vr::TrackedControllerRole_LeftHand : vr::TrackedControllerRole_RightHand );
	props->SetInt32Property( container, vr::Prop_DeviceClass_Int32, vr::TrackedDeviceClass_Controller );
	props->SetBoolProperty( container, vr::Prop_DeviceProvidesBatteryStatus_Bool, false );
	props->SetBoolProperty( container, vr::Prop_WillDriftInYaw_Bool, false );

	auto *input = vr::VRDriverInput();
	input->CreateScalarComponent( container, "/input/trigger/value", &scalar_[ kTrigger ], vr::VRScalarType_Absolute, vr::VRScalarUnits_NormalizedOneSided );
	input->CreateScalarComponent( container, "/input/grip/value", &scalar_[ kGrip ], vr::VRScalarType_Absolute, vr::VRScalarUnits_NormalizedOneSided );
	input->CreateScalarComponent( container, "/input/joystick/x", &scalar_[ kJoyX ], vr::VRScalarType_Absolute, vr::VRScalarUnits_NormalizedTwoSided );
	input->CreateScalarComponent( container, "/input/joystick/y", &scalar_[ kJoyY ], vr::VRScalarType_Absolute, vr::VRScalarUnits_NormalizedTwoSided );

	input->CreateBooleanComponent( container, "/input/trigger/touch", &button_[ kTriggerTouch ] );
	input->CreateBooleanComponent( container, "/input/grip/touch", &button_[ kGripTouch ] );
	input->CreateBooleanComponent( container, "/input/joystick/click", &button_[ kJoyClick ] );
	input->CreateBooleanComponent( container, "/input/joystick/touch", &button_[ kJoyTouch ] );
	input->CreateBooleanComponent( container, left ? "/input/x/click" : "/input/a/click", &button_[ kPrimaryClick ] );
	input->CreateBooleanComponent( container, left ? "/input/x/touch" : "/input/a/touch", &button_[ kPrimaryTouch ] );
	input->CreateBooleanComponent( container, left ? "/input/y/click" : "/input/b/click", &button_[ kSecondaryClick ] );
	input->CreateBooleanComponent( container, left ? "/input/y/touch" : "/input/b/touch", &button_[ kSecondaryTouch ] );
	input->CreateBooleanComponent( container, "/input/system/click", &button_[ kSystemClick ] );
	input->CreateBooleanComponent( container, "/input/system/touch", &button_[ kSystemTouch ] );
	input->CreateBooleanComponent( container, "/input/thumbrest/touch", &button_[ kThumbrestTouch ] );

	input->CreateHapticComponent( container, "/output/haptic", &haptic_ );

	const vr::EVRInputError skeleton_error = input->CreateSkeletonComponent( container, left ? "/input/skeleton/left" : "/input/skeleton/right",
		left ? "/skeleton/hand/left" : "/skeleton/hand/right", "/pose/raw", vr::VRSkeletalTracking_Estimated, nullptr, 0, &skeleton_ );
	if ( skeleton_error != vr::VRInputError_None )
	{
		Log( "%s controller: no skeleton (error %d)", DeviceName( hand_ ), (int)skeleton_error );
		skeleton_ = vr::k_ulInvalidInputComponentHandle;
	}

	pushed_revision_ = ~uint64_t( 0 );
	last_skeleton_ = -1;
	index_ = object_id;
	state_.SetDeviceIndex( hand_, (int32_t)object_id );
	Log( "%s controller active as device %u", DeviceName( hand_ ), object_id );
	return vr::VRInitError_None;
}

void ControllerDevice::Deactivate()
{
	index_ = vr::k_unTrackedDeviceIndexInvalid;
	state_.SetDeviceIndex( hand_, -1 );
}

void ControllerDevice::EnterStandby() {}

void *ControllerDevice::GetComponent( const char * )
{
	return nullptr;
}

void ControllerDevice::DebugRequest( const char *, char *response, uint32_t response_size )
{
	if ( response_size >= 1 )
		response[ 0 ] = 0;
}

vr::DriverPose_t ControllerDevice::GetPose()
{
	return MakePose( state_.Sample( hand_, Now() ) );
}

void ControllerDevice::Update( double now )
{
	const uint32_t index = index_;
	if ( index == vr::k_unTrackedDeviceIndexInvalid )
		return;

	vr::VRServerDriverHost()->TrackedDevicePoseUpdated( index, MakePose( state_.Sample( hand_, now ) ), sizeof( vr::DriverPose_t ) );

	const uint64_t revision = state_.InputRevision( hand_ );
	const bool changed = revision != pushed_revision_;
	if ( changed || now - last_skeleton_ > kSkeletonPeriod )
	{
		const ControllerInput input = state_.Input( hand_ );
		if ( changed )
		{
			PushInputs( input );
			pushed_revision_ = revision;
		}
		PushSkeleton( input );
		last_skeleton_ = now;
	}
}

void ControllerDevice::PushInputs( const ControllerInput &input )
{
	auto *driver_input = vr::VRDriverInput();
	for ( int i = 0; i < kScalarCount; i++ )
		driver_input->UpdateScalarComponent( scalar_[ i ], input.scalar[ i ], 0 );
	for ( int i = 0; i < kButtonCount; i++ )
		driver_input->UpdateBooleanComponent( button_[ i ], input.button[ i ], 0 );
}

void ControllerDevice::PushSkeleton( const ControllerInput &input )
{
	if ( skeleton_ == vr::k_ulInvalidInputComponentHandle )
		return;

	// The fingers a Touch controller can tell: the index by the trigger, the
	// other three by the grip, the thumb by what it rests on.
	const bool thumb_down = input.button[ kJoyTouch ] || input.button[ kPrimaryTouch ] || input.button[ kSecondaryTouch ] || input.button[ kThumbrestTouch ] ||
		input.button[ kSystemTouch ];
	MyFingerCurls curls{};
	curls.thumb = thumb_down ? 0.7f : 0.f;
	curls.index = input.scalar[ kTrigger ] > 0.05f ? 0.25f + 0.75f * input.scalar[ kTrigger ] : ( input.button[ kTriggerTouch ] ? 0.25f : 0.f );
	const float grip = input.scalar[ kGrip ] > 0.05f ? 0.25f + 0.75f * input.scalar[ kGrip ] : ( input.button[ kGripTouch ] ? 0.25f : 0.f );
	curls.middle = curls.ring = curls.pinky = grip;
	const MyFingerSplays splays{};

	vr::VRBoneTransform_t bones[ eBone_Count ];
	MyHandSimulation simulation;
	simulation.ComputeSkeletonTransforms( hand_ == kLeft ? vr::TrackedControllerRole_LeftHand : vr::TrackedControllerRole_RightHand, curls, splays, bones );
	vr::VRDriverInput()->UpdateSkeletonComponent( skeleton_, vr::VRSkeletalMotionRange_WithController, bones, eBone_Count );
	vr::VRDriverInput()->UpdateSkeletonComponent( skeleton_, vr::VRSkeletalMotionRange_WithoutController, bones, eBone_Count );
}

void ControllerDevice::ProcessEvent( const vr::VREvent_t &event )
{
	if ( event.eventType != vr::VREvent_Input_HapticVibration )
		return;
	if ( event.data.hapticVibration.componentHandle != haptic_ )
		return;
	HapticEvent haptic;
	haptic.hand = hand_;
	haptic.time = Now();
	haptic.duration = event.data.hapticVibration.fDurationSeconds;
	haptic.frequency = event.data.hapticVibration.fFrequency;
	haptic.amplitude = event.data.hapticVibration.fAmplitude;
	state_.AddHaptic( haptic );
}

} // namespace puppet
