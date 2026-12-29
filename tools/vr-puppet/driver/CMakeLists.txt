cmake_minimum_required(VERSION 3.20)
project(vrpuppet LANGUAGES CXX)

if(NOT WIN32)
  message(FATAL_ERROR "The driver is written for Windows: the command server uses Winsock.")
endif()

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
# The runtime inside the library, so vrserver needs nothing installed.
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")

# What does not need SteamVR: the state and the command server.
set(CORE_SOURCES
  src/state.cpp
  src/command_server.cpp
)

# SteamVR loads a driver called <name> from <name>/bin/win64/driver_<name>.dll.
add_library(driver_vrpuppet SHARED
  ${CORE_SOURCES}
  src/devices.cpp
  src/device_provider.cpp
  third_party/openvr/hand_simulation.cpp
)
target_include_directories(driver_vrpuppet PRIVATE src third_party/openvr)
target_compile_definitions(driver_vrpuppet PRIVATE _CRT_SECURE_NO_WARNINGS NOMINMAX)
target_link_libraries(driver_vrpuppet PRIVATE ws2_32)

# The folder that is registered in SteamVR: the manifest and the resources of
# vrpuppet/ plus the library.
set(DIST "${CMAKE_CURRENT_SOURCE_DIR}/../dist/vrpuppet")
add_custom_command(TARGET driver_vrpuppet POST_BUILD
  COMMAND ${CMAKE_COMMAND} -E copy_directory "${CMAKE_CURRENT_SOURCE_DIR}/vrpuppet" "${DIST}"
  COMMAND ${CMAKE_COMMAND} -E make_directory "${DIST}/bin/win64"
  COMMAND ${CMAKE_COMMAND} -E copy "$<TARGET_FILE:driver_vrpuppet>" "${DIST}/bin/win64/driver_vrpuppet.dll"
)

# The command parser and the motion maths, without SteamVR.
add_executable(vrpuppet_selftest ${CORE_SOURCES} test/selftest.cpp)
target_include_directories(vrpuppet_selftest PRIVATE src)
target_compile_definitions(vrpuppet_selftest PRIVATE _CRT_SECURE_NO_WARNINGS NOMINMAX)
target_link_libraries(vrpuppet_selftest PRIVATE ws2_32)
