# SPDX-License-Identifier: Apache-2.0
# Run in the user's own non-elevated interactive Windows session.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'

$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$name = "Kakitashi-Resident-$sid"
$exe = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..\target\release\kakitashi.exe')).FullName
$service = New-Object -ComObject Schedule.Service
$service.Connect()
$root = $service.GetFolder('\')
$task = $service.NewTask(0)
$task.RegistrationInfo.Description = 'Kakitashi: start at sign-in and recover an absent resident every five minutes.'
$task.Principal.UserId = $sid
$task.Principal.LogonType = 3 # TASK_LOGON_INTERACTIVE_TOKEN
$task.Principal.RunLevel = 0 # TASK_RUNLEVEL_LUA
$task.Settings.DisallowStartIfOnBatteries = $false
$task.Settings.StopIfGoingOnBatteries = $false
$task.Settings.ExecutionTimeLimit = 'PT0S'
# A scheduled GUI resident may itself be the previous running instance.
# Let the app's mutex handle duplicates and newer versions.
$task.Settings.MultipleInstances = 0 # TASK_INSTANCES_PARALLEL
$logon = $task.Triggers.Create(9) # TASK_TRIGGER_LOGON
$logon.UserId = $sid
$periodic = $task.Triggers.Create(1) # TASK_TRIGGER_TIME
$periodic.StartBoundary = (Get-Date).AddMinutes(5).ToString('yyyy-MM-ddTHH:mm:ss')
$periodic.Repetition.Interval = 'PT5M'
$action = $task.Actions.Create(0) # TASK_ACTION_EXEC
$action.Path = $exe
$action.Arguments = '--scheduled'
$action.WorkingDirectory = Split-Path -Parent $exe
$registered = $root.RegisterTaskDefinition($name, $task, 6, $sid, $null, 3) # CREATE_OR_UPDATE
$registered | Select-Object Name, Enabled, NextRunTime
