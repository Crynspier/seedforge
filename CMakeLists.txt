cmake_minimum_required(VERSION 3.16)
project(seedforge C)

set(CMAKE_C_STANDARD 99)
set(CMAKE_C_STANDARD_REQUIRED ON)

add_library(seedforge INTERFACE)
target_include_directories(seedforge INTERFACE ${CMAKE_CURRENT_SOURCE_DIR}/decoders)

enable_testing()
add_executable(test_seedforge tests/test_seedforge.c)
target_link_libraries(test_seedforge PRIVATE seedforge)
if(UNIX)
  target_link_libraries(test_seedforge PRIVATE m)
endif()
if(MSVC)
  target_compile_options(test_seedforge PRIVATE /W4 /WX)
else()
  target_compile_options(test_seedforge PRIVATE -Wall -Wextra -Werror -O3)
endif()

add_test(NAME seedforge_unit_tests COMMAND test_seedforge WORKING_DIRECTORY ${CMAKE_CURRENT_SOURCE_DIR})
