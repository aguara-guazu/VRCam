// The entry point of the driver: vrserver loads the library, asks
// HmdDriverFactory for the provider and calls Init.
#include "command_server.h"
#include "devices.h"
#include "log.h"
#include "state.h"

#include <atomic>
#include <chrono>
#include <cstring>
#include <memory>
#include <thread>

namespace puppet
{

namespace
{

const char *const kSection = "driver_vrpuppet";

// Period of the device thread: 250 poses per second.
const auto kTick = std::chrono::milliseconds( 4 );

int32_t SettingInt( const char *key, int32_t fallback )
{
	vr::EVRSettingsError error = vr::VRSettingsError_None;
	const int32_t value = vr::VRSettings()->GetInt32( kSection, key, &error );
	return error == vr::VRSettingsError_None ? value : fallback;
}

float SettingFloat( const char *key, float fallback )
{
	vr::EVRSettingsError error = vr::VRSettingsError_None;
	const float value = vr::VRSettings()->GetFloat( kSection, key, &error );
	return error == vr::VRSettingsError_None ? value : fallback;
}

bool SettingBool( const char *key, bool fallback )
{
	vr::EVRSettingsError error = vr::VRSettingsError_None;
	const bool value = vr::VRSettings()->GetBool( kSection, key, &error );
	return error == vr::VRSettingsError_None ? value : fallback;
}

} // namespace

class DeviceProvider : public vr::IServerTrackedDeviceProvider
{
public:
	vr::EVRInitError Init( vr::IVRDriverContext *driver_context ) override
	{
		VR_INIT_SERVER_DRIVER_CONTEXT( driver_context );

		state_ = std::make_unique< State >();
		joystick_timeout_ = SettingInt( "joystick_timeout_ms", 2000 ) / 1000.0;

		if ( SettingBool( "hmd_enable", true ) )
		{
			HmdConfig config;
			config.window_x = SettingInt( "window_x", config.window_x );
			config.window_y = SettingInt( "window_y", config.window_y );
			config.window_width = SettingInt( "window_width", config.window_width );
			config.window_height = SettingInt( "window_height", config.window_height );
			config.render_width = SettingInt( "render_width", config.render_width );
			config.render_height = SettingInt( "render_height", config.render_height );
			config.fov_horizontal_degrees = SettingFloat( "fov_horizontal", config.fov_horizontal_degrees );
			config.fov_vertical_degrees = SettingFloat( "fov_vertical", config.fov_vertical_degrees );
			config.ipd_meters = SettingFloat( "ipd", config.ipd_meters );
			config.display_frequency = SettingFloat( "display_frequency", config.display_frequency );

			hmd_ = std::make_unique< HmdDevice >( *state_, config );
			if ( !vr::VRServerDriverHost()->TrackedDeviceAdded( hmd_->SerialNumber(), vr::TrackedDeviceClass_HMD, hmd_.get() ) )
			{
				Log( "the server did not accept the headset" );
				return vr::VRInitError_Driver_Unknown;
			}
		}

		left_ = std::make_unique< ControllerDevice >( *state_, kLeft );
		right_ = std::make_unique< ControllerDevice >( *state_, kRight );
		if ( !vr::VRServerDriverHost()->TrackedDeviceAdded( left_->SerialNumber(), vr::TrackedDeviceClass_Controller, left_.get() ) ||
			!vr::VRServerDriverHost()->TrackedDeviceAdded( right_->SerialNumber(), vr::TrackedDeviceClass_Controller, right_.get() ) )
		{
			Log( "the server did not accept a controller" );
			return vr::VRInitError_Driver_Unknown;
		}

		const int port = SettingInt( "command_port", 39570 );
		commands_ = std::make_unique< CommandServer >( *state_, port );
		const std::string problem = commands_->Start();
		if ( !problem.empty() )
		{
			// Without commands the devices would stand still for ever: say
			// so in the log and refuse to load, instead of looking alive.
			Log( "command server: %s", problem.c_str() );
			return vr::VRInitError_Driver_Failed;
		}
		Log( "listening for commands on 127.0.0.1:%d (UDP), protocol %d", port, kProtocolVersion );

		running_ = true;
		thread_ = std::thread( &DeviceProvider::DeviceThread, this );
		return vr::VRInitError_None;
	}

	void Cleanup() override
	{
		if ( running_.exchange( false ) && thread_.joinable() )
			thread_.join();
		if ( commands_ )
			commands_->Stop();
		commands_.reset();
		hmd_.reset();
		left_.reset();
		right_.reset();
		state_.reset();
		VR_CLEANUP_SERVER_DRIVER_CONTEXT();
	}

	const char *const *GetInterfaceVersions() override { return vr::k_InterfaceVersions; }

	void RunFrame() override
	{
		vr::VREvent_t event{};
		while ( vr::VRServerDriverHost()->PollNextEvent( &event, sizeof( event ) ) )
		{
			if ( left_ )
				left_->ProcessEvent( event );
			if ( right_ )
				right_->ProcessEvent( event );
		}
	}

	bool ShouldBlockStandbyMode() override { return false; }
	void EnterStandby() override {}
	void LeaveStandby() override {}

private:
	void DeviceThread()
	{
		while ( running_ )
		{
			const double now = Now();
			state_->Watchdog( now, joystick_timeout_ );
			if ( hmd_ )
				hmd_->Update( now );
			left_->Update( now );
			right_->Update( now );
			std::this_thread::sleep_for( kTick );
		}
	}

	std::unique_ptr< State > state_;
	std::unique_ptr< HmdDevice > hmd_;
	std::unique_ptr< ControllerDevice > left_;
	std::unique_ptr< ControllerDevice > right_;
	std::unique_ptr< CommandServer > commands_;
	std::atomic< bool > running_{ false };
	std::thread thread_;
	double joystick_timeout_ = 2.0;
};

} // namespace puppet

static puppet::DeviceProvider g_provider;

extern "C" __declspec( dllexport ) void *HmdDriverFactory( const char *interface_name, int *return_code )
{
	if ( strcmp( vr::IServerTrackedDeviceProvider_Version, interface_name ) == 0 )
		return &g_provider;
	if ( return_code )
		*return_code = vr::VRInitError_Init_InterfaceNotFound;
	return nullptr;
}
