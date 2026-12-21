cmake_minimum_required(VERSION 3.20)
project(LumaPierSetup VERSION "${SETUP_VERSION}" LANGUAGES CXX RC)

if(NOT EXISTS "${SETUP_MSI}")
  message(FATAL_ERROR "Missing LumaPier MSI")
endif()

string(REPLACE "." "," FILE_VERSION "${PROJECT_VERSION}")
configure_file(setup.rc.in setup.rc @ONLY)
add_executable(LumaPierSetup WIN32 setup.cpp "${CMAKE_CURRENT_BINARY_DIR}/setup.rc")
set_target_properties(LumaPierSetup PROPERTIES MSVC_RUNTIME_LIBRARY MultiThreaded)
target_compile_features(LumaPierSetup PRIVATE cxx_std_17)
target_compile_definitions(LumaPierSetup PRIVATE UNICODE _UNICODE WIN32_LEAN_AND_MEAN)
target_compile_options(LumaPierSetup PRIVATE "$<$<COMPILE_LANGUAGE:CXX>:/utf-8;/W4;/WX>")
target_link_libraries(LumaPierSetup PRIVATE msi ole32 shell32)
# Windows Installer requests elevation only after the wizard confirms installation.
target_link_options(LumaPierSetup PRIVATE "/MANIFESTUAC:level='asInvoker' uiAccess='false'" /DEPENDENTLOADFLAG:0x800)
