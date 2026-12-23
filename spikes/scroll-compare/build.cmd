@echo off
rem SPDX-License-Identifier: Apache-2.0
setlocal
pushd "%~dp0"
if not exist target mkdir target
if not defined VSCMD_VER call "%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat" -arch=x64 -no_logo
if errorlevel 1 exit /b 1
cl /nologo /std:c++20 /permissive- /EHsc /W4 /O2 /utf-8 /Fo:target\compare.obj /Fe:target\compare.exe compare.cpp
set code=%errorlevel%
popd
exit /b %code%
