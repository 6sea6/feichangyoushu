param([string]$Target,[string]$Title)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$qaPid=[int](Get-Content (Join-Path $PSScriptRoot 'native-pid.txt'))
$root=[System.Windows.Automation.AutomationElement]::RootElement
$procCondition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ProcessIdProperty,$qaPid)
$dialogCondition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,$Title)
$dialog=$null
$timeout=[DateTime]::UtcNow.AddSeconds(15)
do {
 $windows=$root.FindAll([System.Windows.Automation.TreeScope]::Children,$procCondition)
 foreach($win in $windows){$found=$win.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$dialogCondition);if($found){$dialog=$found;break}}
 if(-not $dialog){Start-Sleep -Milliseconds 150}
} until($dialog -or [DateTime]::UtcNow -gt $timeout)
if(-not $dialog){throw "QA dialog not found: $Title"}
$editCondition=New-Object System.Windows.Automation.AndCondition(
 (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::AutomationIdProperty,'1001')),
 (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Edit)))
$edit=$dialog.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$editCondition)
if(-not $edit){throw 'Observed filename edit not found'}
$value=$edit.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
$value.SetValue($Target)
if($value.Current.Value -ne $Target){throw 'Filename value did not persist'}
$name=if($Title -like '选择*'){'打开(O)'}else{'保存(S)'}
$buttonCondition=New-Object System.Windows.Automation.AndCondition(
 (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,$name)),
 (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Button)))
$button=$dialog.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$buttonCondition)
if(-not $button){throw "Observed file-dialog button not found: $name"}
$button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
Write-Output "Selected $Target in isolated QA dialog $Title"
