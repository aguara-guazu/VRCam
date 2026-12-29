// Writes to the log of vrserver (Steam\logs\vrserver.txt), where every line
// of this driver starts with "vrpuppet:".
#pragma once

#include "openvr_driver.h"

#include <cstdarg>
#include <cstdio>

namespace puppet
{

inline void Log( const char *format, ... )
{
	char buffer[ 1024 ];
	va_list args;
	va_start( args, format );
	vsnprintf( buffer, sizeof( buffer ), format, args );
	va_end( args );
	if ( vr::VRDriverLog() )
		vr::VRDriverLog()->Log( buffer );
}

} // namespace puppet
