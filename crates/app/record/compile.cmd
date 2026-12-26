@echo off
rem SPDX-License-Identifier: Apache-2.0
call "%KAKITASHI_VC%" >nul || exit /b 1
cl /nologo /std:c++17 /EHsc /utf-8 /O1 /MD /Gy /Gw /c /Fo"%KAKITASHI_OBJ%" record\worker.cpp
