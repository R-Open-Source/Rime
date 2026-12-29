#define Payload GetEnv("RIME_PAYLOAD")
#define Version GetEnv("RIME_APP_VERSION")

[Setup]
AppId=R-Open-Source.Rime
AppName=Rime
AppVersion={#Version}
AppVerName=Rime {#GetEnv("RIME_FLAVOR")} {#Version}
UninstallDisplayName=Rime {#GetEnv("RIME_FLAVOR")}
AppPublisher=R Open Source
AppPublisherURL=https://github.com/R-Open-Source/Rime
AppUpdatesURL=https://github.com/R-Open-Source/Rime/releases
VersionInfoVersion={#GetEnv("RIME_FILE_VERSION")}
VersionInfoProductTextVersion={#Version}
DefaultDirName={localappdata}\Programs\Rime
DisableDirPage=no
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
SetupIconFile=..\apps\desktop\icons\rime.ico
UninstallDisplayIcon={app}\rime.exe
OutputDir={#GetEnv("RIME_SETUP_DIR")}
OutputBaseFilename={#GetEnv("RIME_SETUP_NAME")}
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh_CN"; MessagesFile: "{#Payload}\ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Payload}\rime.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Rime"; Filename: "{app}\rime.exe"
Name: "{userdesktop}\Rime"; Filename: "{app}\rime.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rime.exe"; Description: "{cm:LaunchProgram,Rime}"; Flags: postinstall nowait skipifsilent
