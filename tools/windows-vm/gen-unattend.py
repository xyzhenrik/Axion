#!/usr/bin/env python3
"""Generate the unattended-install files into <vm dir>/unattend (not in git).

Writes autounattend.xml, axion-setup.ps1, agent.ps1 and token.txt. Secrets come
from <vm dir>/config.env. The directory is exposed to Windows setup as a virtual
FAT USB drive (QEMU `fat:`), so setup finds autounattend.xml in its root.
"""
import os
import sys
from pathlib import Path
from xml.sax.saxutils import escape

here = Path(__file__).resolve().parent
vm = Path(os.environ.get("AXION_VM_DIR", "/home/henrik/axion-vm"))
cfg = {}
for line in (vm / "config.env").read_text().splitlines():
    line = line.split("#", 1)[0].strip()
    if "=" in line:
        k, v = line.split("=", 1)
        cfg[k.strip()] = v.strip()

user, pw = cfg["GUEST_USER"], cfg["GUEST_PASSWORD"]
index = cfg.get("IMAGE_INDEX", "1")
out = vm / "unattend"
out.mkdir(exist_ok=True)

LANG = "de-DE"
LAB = ["BypassTPMCheck", "BypassSecureBootCheck", "BypassRAMCheck", "BypassCPUCheck", "BypassStorageCheck"]
labconfig = "".join(
    f'        <RunSynchronousCommand wcm:action="add"><Order>{i}</Order>'
    f"<Path>reg add HKLM\\SYSTEM\\Setup\\LabConfig /v {name} /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>\n"
    for i, name in enumerate(LAB, 1)
)
first_logon = (
    "powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "
    "\"$d=(Get-Volume | Where-Object { $_.DriveLetter -and (Test-Path ($_.DriveLetter + ':\\axion-setup.ps1')) } "
    "| Select-Object -First 1).DriveLetter; . ($d + ':\\axion-setup.ps1') -Root ($d + ':\\')\""
)
PK = 'processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS"'

xml = f"""<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
  <settings pass="windowsPE">
    <component name="Microsoft-Windows-International-Core-WinPE" {PK}>
      <SetupUILanguage><UILanguage>{LANG}</UILanguage></SetupUILanguage>
      <InputLocale>{LANG}</InputLocale><SystemLocale>{LANG}</SystemLocale><UILanguage>{LANG}</UILanguage><UserLocale>{LANG}</UserLocale>
    </component>
    <component name="Microsoft-Windows-Setup" {PK}>
      <RunSynchronous>
{labconfig}      </RunSynchronous>
      <DiskConfiguration>
        <WillShowUI>OnError</WillShowUI>
        <Disk wcm:action="add">
          <DiskID>0</DiskID><WillWipeDisk>true</WillWipeDisk>
          <CreatePartitions>
            <CreatePartition wcm:action="add"><Order>1</Order><Type>EFI</Type><Size>300</Size></CreatePartition>
            <CreatePartition wcm:action="add"><Order>2</Order><Type>MSR</Type><Size>16</Size></CreatePartition>
            <CreatePartition wcm:action="add"><Order>3</Order><Type>Primary</Type><Extend>true</Extend></CreatePartition>
          </CreatePartitions>
          <ModifyPartitions>
            <ModifyPartition wcm:action="add"><Order>1</Order><PartitionID>1</PartitionID><Format>FAT32</Format><Label>System</Label></ModifyPartition>
            <ModifyPartition wcm:action="add"><Order>2</Order><PartitionID>2</PartitionID></ModifyPartition>
            <ModifyPartition wcm:action="add"><Order>3</Order><PartitionID>3</PartitionID><Format>NTFS</Format><Label>Windows</Label><Letter>C</Letter></ModifyPartition>
          </ModifyPartitions>
        </Disk>
      </DiskConfiguration>
      <ImageInstall><OSImage>
        <InstallTo><DiskID>0</DiskID><PartitionID>3</PartitionID></InstallTo>
        <InstallFrom><MetaData wcm:action="add"><Key>/IMAGE/INDEX</Key><Value>{index}</Value></MetaData></InstallFrom>
        <WillShowUI>OnError</WillShowUI>
      </OSImage></ImageInstall>
      <UserData><AcceptEula>true</AcceptEula><ProductKey><Key></Key><WillShowUI>OnError</WillShowUI></ProductKey></UserData>
    </component>
  </settings>
  <settings pass="specialize">
    <component name="Microsoft-Windows-Shell-Setup" {PK}>
      <ComputerName>AXIONWIN</ComputerName>
      <TimeZone>W. Europe Standard Time</TimeZone>
    </component>
    <component name="Microsoft-Windows-Deployment" {PK}>
      <RunSynchronous>
        <RunSynchronousCommand wcm:action="add"><Order>1</Order><Path>reg add HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\OOBE /v BypassNRO /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
      </RunSynchronous>
    </component>
  </settings>
  <settings pass="oobeSystem">
    <component name="Microsoft-Windows-International-Core" {PK}>
      <InputLocale>{LANG}</InputLocale><SystemLocale>{LANG}</SystemLocale><UILanguage>{LANG}</UILanguage><UserLocale>{LANG}</UserLocale>
    </component>
    <component name="Microsoft-Windows-Shell-Setup" {PK}>
      <OOBE>
        <HideEULAPage>true</HideEULAPage><HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>
        <HideOnlineAccountScreens>true</HideOnlineAccountScreens><HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>
        <HideLocalAccountScreen>true</HideLocalAccountScreen>
        <ProtectYourPC>3</ProtectYourPC><SkipMachineOOBE>true</SkipMachineOOBE><SkipUserOOBE>true</SkipUserOOBE>
      </OOBE>
      <UserAccounts><LocalAccounts><LocalAccount wcm:action="add">
        <Name>{user}</Name><DisplayName>{user}</DisplayName><Group>Administrators</Group>
        <Password><Value>{escape(pw)}</Value><PlainText>true</PlainText></Password>
      </LocalAccount></LocalAccounts></UserAccounts>
      <AutoLogon><Enabled>true</Enabled><LogonCount>999999</LogonCount><Username>{user}</Username>
        <Password><Value>{escape(pw)}</Value><PlainText>true</PlainText></Password></AutoLogon>
      <FirstLogonCommands>
        <SynchronousCommand wcm:action="add"><Order>1</Order><CommandLine>{escape(first_logon)}</CommandLine></SynchronousCommand>
      </FirstLogonCommands>
    </component>
  </settings>
</unattend>
"""
(out / "autounattend.xml").write_text(xml, encoding="utf-8")
(out / "token.txt").write_text(cfg["AGENT_TOKEN"])
for name in ("axion-setup.ps1", "agent.ps1"):
    (out / name).write_bytes((here / "guest" / name).read_bytes())
print(f"unattend files written to {out}", file=sys.stderr)
