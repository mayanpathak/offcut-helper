@echo off
rem Offcut Helper, the weekly real check: double-click this file (plan H16).
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0weekly-check.ps1" %*
