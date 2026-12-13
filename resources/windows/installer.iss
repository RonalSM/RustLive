; Instalador de RustLive para Windows (Inno Setup 6). Lo compila
; scripts/package-windows.sh, que pasa la versión y la carpeta con RustLive.exe y
; las licencias:
;
;   ISCC /DAppVersion=X.Y.Z /DAppFiles=<carpeta> /O<salida> installer.iss
;
; Se instala para el usuario (en %LOCALAPPDATA%\Programs\RustLive), sin pedir
; permisos de administrador; una versión nueva se instala encima de la anterior.
; Los ajustes y los registros no se tocan al desinstalar.

#ifndef AppVersion
  #error Falta /DAppVersion
#endif
#ifndef AppFiles
  #error Falta /DAppFiles (la carpeta con RustLive.exe)
#endif
; «1.2.3-beta.1» → 1.2.3: los datos de versión del .exe sólo admiten números.
#define FileVersion Copy(AppVersion, 1, Pos("-", AppVersion + "-") - 1)

[Setup]
; Identifica la instalación entre versiones: no se cambia nunca.
AppId={{C9B4408E-A3C3-4D21-AE04-1F457E64FB2D}
AppName=RustLive
AppVersion={#AppVersion}
AppVerName=RustLive {#AppVersion}
AppPublisher=RonalSM
AppPublisherURL=https://github.com/RonalSM/rustlive
AppSupportURL=https://github.com/RonalSM/rustlive/issues
AppUpdatesURL=https://github.com/RonalSM/rustlive/releases
AppCopyright=© 2026 Desi. Based on Midulive by midudev
VersionInfoVersion={#FileVersion}
PrivilegesRequired=lowest
DefaultDirName={autopf}\RustLive
DisableProgramGroupPage=yes
; Windows 10 2004 o posterior, de 64 bits.
MinVersion=10.0.19041
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Si RustLive está abierta, el instalador pide cerrarla antes de copiar nada.
CloseApplications=yes
RestartApplications=no
SetupIconFile=AppIcon.ico
UninstallDisplayIcon={app}\RustLive.exe
UninstallDisplayName=RustLive
WizardStyle=modern
ShowLanguageDialog=auto
Compression=lzma2/max
SolidCompression=yes
OutputBaseFilename=RustLive-{#AppVersion}-windows-x64-setup

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#AppFiles}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\RustLive"; Filename: "{app}\RustLive.exe"
Name: "{autodesktop}\RustLive"; Filename: "{app}\RustLive.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\RustLive.exe"; Description: "{cm:LaunchProgram,RustLive}"; Flags: nowait postinstall skipifsilent
