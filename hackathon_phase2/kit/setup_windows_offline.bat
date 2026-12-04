@echo off
REM Offline setup (no internet): installs the kit's Python packages from the wheels_windows folder.
REM Put the folder wheels_windows next to the kit folder (…\wheels_windows\py3.11, py3.12, py3.13).
for /f "tokens=2 delims= " %%v in ('python --version') do set PYV=%%v
for /f "tokens=1,2 delims=." %%a in ("%PYV%") do set PYMM=%%a.%%b
echo Python %PYV% -> using wheels for %PYMM%
set W=%~dp0..\wheels_windows\py%PYMM%
if not exist "%W%" (echo No wheels for Python %PYMM% in %W% & pause & exit /b 1)
python -m pip install --no-index --find-links "%W%" numpy h5py scipy matplotlib rasterio pyproj shapely
python "%~dp0nisar_pol.py" -h
echo.
echo Done. Test:  python "%~dp0nisar_pol.py" layers D:\nisar\FILE.h5
pause
