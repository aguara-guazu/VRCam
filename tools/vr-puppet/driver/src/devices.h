// The three virtual devices: a headset with a window instead of lenses and
// two controllers that present themselves as Meta Touch controllers, so that
// applications use for them the bindings they ship for the real ones.
#pragma once

#include "openvr_driver.h"
#include "state.h"

#include <atomic>
#include <string>

namespace puppet
{

struct HmdConfig
{
	int window_x = 0;
	int window_y = 0;
	// Each eye gets half the width: 640 x 720 has the shape of the field of
	// view below, so the window shows the eyes without stretching them.
	int window_width = 1280;
	int window_height = 720;
	int render_width = 1440;
	int render_height = 1600;
	float fov_horizontal_degrees = 90;
	float fov_vertical_degrees = 96.7f;
	float ipd_meters = 0.063f;
	float display_frequency = 90;
};

vr::DriverPose_t MakePose( const PoseSample &sample );

class HmdDevice : public vr::ITrackedDeviceServerDriver, public vr::IVRDisplayComponent
{
public:
	HmdDevice( State &state, const HmdConfig &config );

	const char *SerialNumber() const { return "VRPUPPET_HMD"; }

	// Called by the device thread.
	void Update( double now );

	// ITrackedDeviceServerDriver
	vr::EVRInitError Activate( uint32_t object_id ) override;
	void Deactivate() override;
	void EnterStandby() override;
	void *GetComponent( const char *component_name_and_version ) override;
	void DebugRequest( const char *request, char *response, uint32_t response_size ) override;
	vr::DriverPose_t GetPose() override;

	// IVRDisplayComponent
	void GetWindowBounds( int32_t *x, int32_t *y, uint32_t *width, uint32_t *height ) override;
	bool IsDisplayOnDesktop() override;
	bool IsDisplayRealDisplay() override;
	void GetRecommendedRenderTargetSize( uint32_t *width, uint32_t *height ) override;
	void GetEyeOutputViewport( vr::EVREye eye, uint32_t *x, uint32_t *y, uint32_t *width, uint32_t *height ) override;
	void GetProjectionRaw( vr::EVREye eye, float *left, float *right, float *top, float *bottom ) override;
	vr::DistortionCoordinates_t ComputeDistortion( vr::EVREye eye, float u, float v ) override;
	bool ComputeInverseDistortion( vr::HmdVector2_t *result, vr::EVREye eye, uint32_t channel, float u, float v ) override;

private:
	State &state_;
	HmdConfig config_;
	std::atomic< uint32_t > index_{ vr::k_unTrackedDeviceIndexInvalid };
	vr::VRInputComponentHandle_t proximity_ = vr::k_ulInvalidInputComponentHandle;
};

class ControllerDevice : public vr::ITrackedDeviceServerDriver
{
public:
	ControllerDevice( State &state, int hand ); // kLeft or kRight

	const char *SerialNumber() const { return serial_.c_str(); }

	// Called by the device thread.
	void Update( double now );
	// Called from RunFrame with each event of the server.
	void ProcessEvent( const vr::VREvent_t &event );

	// ITrackedDeviceServerDriver
	vr::EVRInitError Activate( uint32_t object_id ) override;
	void Deactivate() override;
	void EnterStandby() override;
	void *GetComponent( const char *component_name_and_version ) override;
	void DebugRequest( const char *request, char *response, uint32_t response_size ) override;
	vr::DriverPose_t GetPose() override;

private:
	void PushInputs( const ControllerInput &input );
	void PushSkeleton( const ControllerInput &input );

	State &state_;
	int hand_;
	std::string serial_;
	std::atomic< uint32_t > index_{ vr::k_unTrackedDeviceIndexInvalid };

	vr::VRInputComponentHandle_t scalar_[ kScalarCount ] = {};
	vr::VRInputComponentHandle_t button_[ kButtonCount ] = {};
	vr::VRInputComponentHandle_t haptic_ = vr::k_ulInvalidInputComponentHandle;
	vr::VRInputComponentHandle_t skeleton_ = vr::k_ulInvalidInputComponentHandle;

	uint64_t pushed_revision_ = ~uint64_t( 0 );
	double last_skeleton_ = -1;
};

} // namespace puppet
