; Nitro Cam Companion installer (NSIS 3), in English, Spanish and Japanese.
;
; It is not compiled by hand: build.ps1 does it, and passes it this data:
;   /DVERSION=0.1.0     version, the one in Cargo.toml
;   /DEXE=...           path of the already built vrcam-companion.exe
;   /DCAMERA=...        path of the already built vrcam_camera.dll
;   /DICON=...          path of the icon (assets\vrcam-companion.ico)
;   /DOUTFILE=...       path of the installer that is generated
;   /DPUBLISHER=...     optional: who publishes the app
;   /DDEV_TEST=1        optional: test variant (see below)
;
; What the installer does:
;   - asks for the language (English, Español, 日本語). The installer, the
;     uninstaller and the app use it. In a silent installation (/S) it is
;     given with /LANG=en, /LANG=es or /LANG=ja; without it, the language of
;     the previous installation or the one of Windows is used;
;   - copies the app to "Program Files" and creates the Start menu shortcut;
;   - records it in the list of installed programs, with its uninstaller;
;   - with /S /RELAUNCH, which is how the app updates itself (src\update.rs),
;     opens the app at the end;
;   - adds the Windows firewall rules the app needs, only from the local
;     network: for VRChat to find it through OSCQuery (mDNS: UDP 5353), and
;     for a phone to connect when it is used as the camera (TCP and UDP
;     29570). Without them, Windows asks the first time the app is opened;
;   - adds the virtual camera, "Nitro Cam", to the cameras of Windows, for OBS and
;     other programs (vrcam_camera.dll, registered with regsvr32). It shows
;     something only when it is turned on in the app.
; The uninstaller removes all of that. Neither of them touches the user's
; configuration (%APPDATA%\VRCam Companion) or photos (Pictures\Nitro Cam).
;
; The app was called VRCam Companion until version 0.4.0. What nobody sees keeps
; that name (APP_ID, the files), so that this installer updates those versions
; instead of leaving two; what is seen under the old name is replaced.

Unicode true
ManifestDPIAware true
; zlib: the compression module that shares NSIS's zlib/libpng license.
SetCompressor zlib

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"

!ifndef VERSION
  !error "VERSION is missing. The installer is compiled with build.ps1."
!endif
!ifndef EXE
  !error "EXE is missing. The installer is compiled with build.ps1."
!endif
!ifndef CAMERA
  !error "CAMERA is missing. The installer is compiled with build.ps1."
!endif
!ifndef ICON
  !error "ICON is missing. The installer is compiled with build.ps1."
!endif
!ifndef OUTFILE
  !error "OUTFILE is missing. The installer is compiled with build.ps1."
!endif

!define APP_NAME "Nitro Cam Companion"
!define APP_ID "VRCam Companion"
!define APP_EXE "vrcam-companion.exe"
!define CAMERA_DLL "vrcam_camera.dll"
!define UNINSTALLER "uninstall.exe"

; Names shared with the app. If they change there, they change here: the
; window class and the quit message are in src\gui.rs, the start with Windows
; entry in src\autostart.rs, and the language value in src\i18n.rs.
!define WINDOW_CLASS "VRCamCompanionWindow"
!define QUIT_MESSAGE "VRCamCompanion.Quit"
!define RUN_VALUE "${APP_ID}"
!define LANGUAGE_VALUE "Language"

; Firewall rules. The name identifies them: they are removed by that name on
; uninstalling. Name and description are the same in every language. The port
; of the phone is the default one in src\config.rs.
!define RULE_NAME "Nitro Cam Companion (mDNS)"
!define RULE_TEXT "Lets VRChat find Nitro Cam Companion on this computer (mDNS, UDP 5353, local network only)."
!define PHONE_RULE_NAME "Nitro Cam Companion (phone)"
!define PHONE_RULE_TEXT "Lets a phone on the local network connect to Nitro Cam Companion to use it as the camera (TCP and UDP 29570)."
!define PHONE_PORT 29570
; The ones of the versions called VRCam Companion.
!define OLD_RULE_NAME "${APP_ID} (mDNS)"
!define OLD_PHONE_RULE_NAME "${APP_ID} (phone)"

!ifdef DEV_TEST
  ; Test variant (build.ps1 -DevTest), for tools\dev\installer_test.py.
  ; It does the same steps without asking for permissions or changing the
  ; machine: it installs wherever /D= says, writes to its own key in the
  ; user's registry, leaves the shortcut in the installation folder and,
  ; instead of netsh and regsvr32, runs the commands in the VRCAM_TEST_NETSH
  ; and VRCAM_TEST_REGSVR32 environment variables. It is not an installer to
  ; deliver.
  !define LEVEL user
  !define ROOT HKCU
  !define CONTEXT current
  !define TITLE "${APP_NAME} (installer test variant)"
  !define APP_KEY "Software\VRCamCompanionInstallerTest\App"
  !define UNINSTALL_KEY "Software\VRCamCompanionInstallerTest\Uninstall"
  !define RUN_KEY "Software\VRCamCompanionInstallerTest\Run"
  !define APPROVED_KEY "Software\VRCamCompanionInstallerTest\StartupApproved"
  !define SHORTCUT "$INSTDIR\${APP_NAME}.lnk"
  !define OLD_SHORTCUT "$INSTDIR\${APP_ID}.lnk"
!else
  ; Installs for the whole machine and changes the firewall: needs administrator.
  !define LEVEL admin
  !define ROOT HKLM
  !define CONTEXT all
  !define TITLE "${APP_NAME}"
  !define APP_KEY "Software\${APP_ID}"
  !define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
  !define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
  !define APPROVED_KEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
  !define SHORTCUT "$SMPROGRAMS\${APP_NAME}.lnk"
  !define OLD_SHORTCUT "$SMPROGRAMS\${APP_ID}.lnk"
!endif

RequestExecutionLevel ${LEVEL}
Name "${TITLE}"
OutFile "${OUTFILE}"
InstallDir "$PROGRAMFILES64\${APP_NAME}"
BrandingText "${APP_NAME} ${VERSION}"
ShowInstDetails show
ShowUninstDetails show

; Folder of the photos inside "Pictures", for the last page: the one of when it
; was called VRCam goes on if it is there (src\output.rs).
Var PhotoFolder

; ------------------------------------------------------------------ Pages

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING

; Language dialog: always shown, with the three languages, and with the
; language of the previous installation (or the one of Windows) selected.
; The choice is remembered for the uninstaller.
!define MUI_LANGDLL_REGISTRY_ROOT "${ROOT}"
!define MUI_LANGDLL_REGISTRY_KEY "${APP_KEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "InstallerLanguage"
!define MUI_LANGDLL_ALWAYSSHOW
!define MUI_LANGDLL_ALLLANGUAGES
!define MUI_LANGDLL_WINDOWTITLE "${APP_NAME}"
!define MUI_LANGDLL_INFO "Language · Idioma · 言語"

!define MUI_WELCOMEPAGE_TITLE "$(WelcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(WelcomeText)"

!define MUI_FINISHPAGE_TITLE "$(FinishTitle)"
!define MUI_FINISHPAGE_TEXT "$(FinishText)"
!define MUI_FINISHPAGE_TEXT_LARGE
; A library of the virtual camera that was in use is deleted when Windows
; restarts, which nobody has to do for that.
!define MUI_FINISHPAGE_NOREBOOTSUPPORT
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "$(RunText)"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchApp

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; The first one is the language used when Windows is in none of the three.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SpanishInternational"
!insertmacro MUI_LANGUAGE "Japanese"

; ------------------------------------------------------------------ Texts

LangString WelcomeTitle ${LANG_ENGLISH} "${APP_NAME} ${VERSION} Setup"
LangString WelcomeTitle ${LANG_SPANISHINTERNATIONAL} "Instalación de ${APP_NAME} ${VERSION}"
LangString WelcomeTitle ${LANG_JAPANESE} "${APP_NAME} ${VERSION} のセットアップ"

LangString WelcomeText ${LANG_ENGLISH} "This wizard installs ${APP_NAME}, the app that goes with the Nitro Cam camera in VRChat: it saves the photos and makes the controllers vibrate.$\r$\n$\r$\nIt also adds two rules to the Windows firewall, for the local network only: one so that VRChat can find the app on this computer (mDNS: UDP port 5353), and one so that a phone can connect to use it as the camera (port 29570). Without them, Windows asks the first time the app is opened.$\r$\n$\r$\nAnd it adds the virtual camera $\"Nitro Cam$\" to this computer, for OBS and other programs.$\r$\n$\r$\nIf ${APP_NAME} is open, the wizard closes it before copying the files.$\r$\n$\r$\nClick Next to continue."
LangString WelcomeText ${LANG_SPANISHINTERNATIONAL} "Este asistente instala ${APP_NAME}, la aplicación que acompaña a la cámara Nitro Cam en VRChat: guarda las fotos y hace vibrar los controles.$\r$\n$\r$\nTambién agrega dos reglas al cortafuegos de Windows, solo para la red local: una para que VRChat pueda encontrar la aplicación en este equipo (mDNS: puerto UDP 5353) y otra para que un celular pueda conectarse y usarse como cámara (puerto 29570). Sin ellas, Windows lo pregunta la primera vez que se abre la aplicación.$\r$\n$\r$\nY agrega a este equipo la cámara virtual «Nitro Cam», para OBS y otros programas.$\r$\n$\r$\nSi ${APP_NAME} está abierta, el asistente la cierra antes de copiar los archivos.$\r$\n$\r$\nHaga clic en Siguiente para continuar."
LangString WelcomeText ${LANG_JAPANESE} "このウィザードは ${APP_NAME} をインストールします。VRChat のカメラ「Nitro Cam」と一緒に使うアプリで、写真の保存とコントローラーの振動を行います。$\r$\n$\r$\nあわせて、Windows ファイアウォールに規則を 2 つ追加します（どちらもローカル ネットワークからのみ）。VRChat がこのパソコン上のアプリを見つけるための規則（mDNS: UDP ポート 5353）と、スマホをカメラとして接続するための規則（ポート 29570）です。規則がない場合は、アプリの初回起動時に Windows が確認を表示します。$\r$\n$\r$\nまた、OBS などのアプリで使える仮想カメラ「Nitro Cam」をこのパソコンに追加します。$\r$\n$\r$\n${APP_NAME} が起動している場合は、ファイルをコピーする前にウィザードが終了させます。$\r$\n$\r$\n続行するには [次へ] をクリックしてください。"

LangString FinishTitle ${LANG_ENGLISH} "${APP_NAME} is installed"
LangString FinishTitle ${LANG_SPANISHINTERNATIONAL} "${APP_NAME} quedó instalada"
LangString FinishTitle ${LANG_JAPANESE} "${APP_NAME} をインストールしました"

LangString FinishText ${LANG_ENGLISH} "The app is in the Start menu. When opened it stays in the system tray, next to the clock.$\r$\n$\r$\nPhotos are saved in the Pictures\$PhotoFolder folder: the RAW files in $\"raws$\" and the developed photos in $\"pictures$\". The RAW folder can be changed from the app's window.$\r$\n$\r$\nThe app opens in the language chosen here. It can be changed from the menu of its tray icon."
LangString FinishText ${LANG_SPANISHINTERNATIONAL} "La aplicación está en el menú Inicio. Al abrirla queda en la bandeja del sistema, junto al reloj.$\r$\n$\r$\nLas fotos se guardan en la carpeta Imágenes\$PhotoFolder: los RAW en «raws» y las fotos reveladas en «pictures». La carpeta de los RAW se puede cambiar desde la ventana de la aplicación.$\r$\n$\r$\nLa aplicación se abre en el idioma elegido aquí. Se puede cambiar desde el menú de su icono de la bandeja."
LangString FinishText ${LANG_JAPANESE} "アプリはスタート メニューにあります。起動すると、時計の横のシステム トレイに常駐します。$\r$\n$\r$\n写真は「ピクチャ\$PhotoFolder」フォルダーに保存されます。RAW は「raws」、現像済みの写真は「pictures」に入ります。RAW フォルダーはアプリのウィンドウから変更できます。$\r$\n$\r$\nアプリはここで選んだ言語で起動します。言語はトレイ アイコンのメニューから変更できます。"

LangString RunText ${LANG_ENGLISH} "Open ${APP_NAME}"
LangString RunText ${LANG_SPANISHINTERNATIONAL} "Abrir ${APP_NAME}"
LangString RunText ${LANG_JAPANESE} "${APP_NAME} を起動する"

LangString Needs64 ${LANG_ENGLISH} "${APP_NAME} needs a 64-bit version of Windows."
LangString Needs64 ${LANG_SPANISHINTERNATIONAL} "${APP_NAME} necesita una versión de Windows de 64 bits."
LangString Needs64 ${LANG_JAPANESE} "${APP_NAME} には 64 ビット版の Windows が必要です。"

LangString Closing ${LANG_ENGLISH} "Closing ${APP_NAME}..."
LangString Closing ${LANG_SPANISHINTERNATIONAL} "Cerrando ${APP_NAME}..."
LangString Closing ${LANG_JAPANESE} "${APP_NAME} を終了しています..."

LangString StillOpen ${LANG_ENGLISH} "${APP_NAME} is still open and could not be closed.$\r$\n$\r$\nClose it from its system tray icon (right-click, $\"Quit$\") and choose Retry."
LangString StillOpen ${LANG_SPANISHINTERNATIONAL} "${APP_NAME} sigue abierta y no se pudo cerrar.$\r$\n$\r$\nCiérrela desde su icono de la bandeja del sistema (clic derecho, «Salir») y elija Reintentar."
LangString StillOpen ${LANG_JAPANESE} "${APP_NAME} が起動したままで、終了できませんでした。$\r$\n$\r$\nシステム トレイのアイコンを右クリックして「終了」を選んでから、[再試行] を選んでください。"

LangString CloseFailed ${LANG_ENGLISH} "Could not close ${APP_NAME}."
LangString CloseFailed ${LANG_SPANISHINTERNATIONAL} "No se pudo cerrar ${APP_NAME}."
LangString CloseFailed ${LANG_JAPANESE} "${APP_NAME} を終了できませんでした。"

LangString RuleAdding ${LANG_ENGLISH} "Adding the Windows firewall rules"
LangString RuleAdding ${LANG_SPANISHINTERNATIONAL} "Agregando las reglas del cortafuegos de Windows"
LangString RuleAdding ${LANG_JAPANESE} "Windows ファイアウォールの規則を追加しています"

; $0 is the exit code of netsh.
LangString RuleFailed ${LANG_ENGLISH} "Could not add the firewall rule (netsh returned $0)."
LangString RuleFailed ${LANG_SPANISHINTERNATIONAL} "No se pudo agregar la regla del cortafuegos (netsh devolvió $0)."
LangString RuleFailed ${LANG_JAPANESE} "ファイアウォールの規則を追加できませんでした（netsh の戻り値: $0）。"

LangString RuleFailedBox ${LANG_ENGLISH} "The Windows firewall rule could not be added.$\r$\n$\r$\nThe app was installed. The first time you open it, Windows may ask whether to allow it to use the network: accept for private networks."
LangString RuleFailedBox ${LANG_SPANISHINTERNATIONAL} "No se pudo agregar la regla del cortafuegos de Windows.$\r$\n$\r$\nLa aplicación quedó instalada. La primera vez que la abra, Windows puede preguntar si le permite usar la red: acepte para las redes privadas."
LangString RuleFailedBox ${LANG_JAPANESE} "Windows ファイアウォールの規則を追加できませんでした。$\r$\n$\r$\nアプリはインストールされています。初回起動時に、ネットワークの使用を許可するかどうかを Windows が確認することがあります。プライベート ネットワークについて許可してください。"

LangString RuleRemoving ${LANG_ENGLISH} "Removing the Windows firewall rules"
LangString RuleRemoving ${LANG_SPANISHINTERNATIONAL} "Quitando las reglas del cortafuegos de Windows"
LangString RuleRemoving ${LANG_JAPANESE} "Windows ファイアウォールの規則を削除しています"

LangString CameraAdding ${LANG_ENGLISH} "Adding the virtual camera"
LangString CameraAdding ${LANG_SPANISHINTERNATIONAL} "Agregando la cámara virtual"
LangString CameraAdding ${LANG_JAPANESE} "仮想カメラを追加しています"

; $0 is the exit code of regsvr32.
LangString CameraFailed ${LANG_ENGLISH} "Could not add the virtual camera (regsvr32 returned $0)."
LangString CameraFailed ${LANG_SPANISHINTERNATIONAL} "No se pudo agregar la cámara virtual (regsvr32 devolvió $0)."
LangString CameraFailed ${LANG_JAPANESE} "仮想カメラを追加できませんでした（regsvr32 の戻り値: $0）。"

LangString CameraFailedBox ${LANG_ENGLISH} "The virtual camera could not be added.$\r$\n$\r$\nThe app was installed and everything else works. To have the camera in OBS, run this installer again."
LangString CameraFailedBox ${LANG_SPANISHINTERNATIONAL} "No se pudo agregar la cámara virtual.$\r$\n$\r$\nLa aplicación quedó instalada y lo demás funciona. Para tener la cámara en OBS, ejecute de nuevo este instalador."
LangString CameraFailedBox ${LANG_JAPANESE} "仮想カメラを追加できませんでした。$\r$\n$\r$\nアプリはインストールされており、ほかの機能は使えます。OBS でカメラを使うには、このインストーラーをもう一度実行してください。"

LangString CameraRemoving ${LANG_ENGLISH} "Removing the virtual camera"
LangString CameraRemoving ${LANG_SPANISHINTERNATIONAL} "Quitando la cámara virtual"
LangString CameraRemoving ${LANG_JAPANESE} "仮想カメラを削除しています"

; Version data of the installer, what Explorer shows.
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileDescription" "${APP_NAME} Setup"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductVersion" "${VERSION}"
!ifdef PUBLISHER
  VIAddVersionKey /LANG=${LANG_ENGLISH} "CompanyName" "${PUBLISHER}"
  VIAddVersionKey /LANG=${LANG_ENGLISH} "LegalCopyright" "${PUBLISHER}"
!else
  VIAddVersionKey /LANG=${LANG_ENGLISH} "LegalCopyright" ""
!endif

; ------------------------------------------------------- Closing the app

; If the app is open, asks it to close and waits for it to release its
; executable. It goes in the installer (update) and in the uninstaller.
!macro CloseRunningApp PREFIX
Function ${PREFIX}CloseRunningApp
  again:
  FindWindow $0 "${WINDOW_CLASS}"
  ${If} $0 != 0
    DetailPrint "$(Closing)"
    ; The same registered message the app's window waits for.
    System::Call 'user32::RegisterWindowMessageW(w "${QUIT_MESSAGE}") i .r1'
    System::Call 'user32::PostMessageW(p r0, i r1, p 0, p 0)'
    ; Up to 10 seconds for the window to go away.
    StrCpy $2 0
    ${Do}
      Sleep 250
      IntOp $2 $2 + 1
      FindWindow $0 "${WINDOW_CLASS}"
      ${If} $0 == 0
      ${OrIf} $2 >= 40
        ${ExitDo}
      ${EndIf}
    ${Loop}
  ${EndIf}
  ; The executable is released when the process ends completely: deleting it
  ; is tried until Windows allows it (if it does not exist, it is not an error).
  StrCpy $2 0
  ${Do}
    ClearErrors
    Delete "$INSTDIR\${APP_EXE}"
    ${IfNot} ${Errors}
      Return
    ${EndIf}
    Sleep 250
    IntOp $2 $2 + 1
  ${LoopUntil} $2 >= 20
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(StillOpen)" /SD IDCANCEL IDRETRY again
  Abort "$(CloseFailed)"
FunctionEnd
!macroend

!insertmacro CloseRunningApp ""
!insertmacro CloseRunningApp "un."

; --------------------------------------------------------------- Firewall

; Runs netsh with the arguments in $R0 and leaves its exit code in $0.
!macro RunNetsh PREFIX
Function ${PREFIX}RunNetsh
  !ifdef DEV_TEST
    ReadEnvStr $R1 "VRCAM_TEST_NETSH"
  !else
    StrCpy $R1 '"$SYSDIR\netsh.exe"'
  !endif
  nsExec::Exec '$R1 $R0'
  Pop $0
FunctionEnd
!macroend

!insertmacro RunNetsh ""
!insertmacro RunNetsh "un."

; --------------------------------------------------------- Virtual camera

; Runs regsvr32 with the arguments in $R0 and leaves its exit code in $0. The
; one of 64 bits, as the library: the installer is of 32.
!macro RunRegsvr32 PREFIX
Function ${PREFIX}RunRegsvr32
  !ifdef DEV_TEST
    ReadEnvStr $R1 "VRCAM_TEST_REGSVR32"
  !else
    StrCpy $R1 '"$WINDIR\sysnative\regsvr32.exe"'
  !endif
  nsExec::Exec '$R1 $R0'
  Pop $0
FunctionEnd
!macroend

!insertmacro RunRegsvr32 ""
!insertmacro RunRegsvr32 "un."

; Takes the library away. A program that has the camera open, or had it, does
; not let it be deleted until it closes, but it can be given another name: that
; is deleted by the next installation or when Windows restarts.
!macro RemoveCamera PREFIX
Function ${PREFIX}RemoveCamera
  Delete "$INSTDIR\${CAMERA_DLL}.*.old"
  ClearErrors
  Delete "$INSTDIR\${CAMERA_DLL}"
  ${If} ${Errors}
    StrCpy $2 0
    ${Do}
      IntOp $2 $2 + 1
    ${LoopWhile} ${FileExists} "$INSTDIR\${CAMERA_DLL}.$2.old"
    Rename "$INSTDIR\${CAMERA_DLL}" "$INSTDIR\${CAMERA_DLL}.$2.old"
    Delete /REBOOTOK "$INSTDIR\${CAMERA_DLL}.$2.old"
  ${EndIf}
  ClearErrors
FunctionEnd
!macroend

!insertmacro RemoveCamera ""
!insertmacro RemoveCamera "un."

; ----------------------------------------------------------- Installation

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(Needs64)" /SD IDOK
    Abort
  ${EndIf}
  ; The installer is 32-bit: without this it would use the 32-bit view of the registry.
  SetRegView 64
  ; Language: the one given with /LANG= or, without it, the one chosen in the
  ; dialog. A silent installation shows no dialog: it keeps the language of
  ; the previous installation or, failing that, the one of Windows.
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/LANG=" $R1
  ${If} ${Errors}
    StrCpy $R1 ""
  ${EndIf}
  ${If} $R1 == "en"
    StrCpy $LANGUAGE ${LANG_ENGLISH}
  ${ElseIf} $R1 == "es"
    StrCpy $LANGUAGE ${LANG_SPANISHINTERNATIONAL}
  ${ElseIf} $R1 == "ja"
    StrCpy $LANGUAGE ${LANG_JAPANESE}
  ${Else}
    !insertmacro MUI_LANGDLL_DISPLAY
  ${EndIf}
  StrCpy $PhotoFolder "Nitro Cam"
  ${If} ${FileExists} "$PICTURES\VRCam\*.*"
    StrCpy $PhotoFolder "VRCam"
  ${EndIf}
  ; An update goes to the same folder as the previous installation.
  ReadRegStr $0 ${ROOT} "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $0 != ""
    StrCpy $INSTDIR $0
  ${EndIf}
FunctionEnd

; Adds one rule and notes in $R2 if it failed. Inbound, only that port, only
; this program and only from the local network.
!macro AddRule NAME TEXT PROTOCOL PORT
  StrCpy $R0 'advfirewall firewall add rule name="${NAME}" description="${TEXT}" dir=in action=allow program="$INSTDIR\${APP_EXE}" protocol=${PROTOCOL} localport=${PORT} remoteip=LocalSubnet profile=any enable=yes'
  Call RunNetsh
  ${If} $0 != 0
    StrCpy $R2 $0
  ${EndIf}
!macroend

Function AddFirewallRules
  DetailPrint "$(RuleAdding)"
  ; First the ones a previous installation may have left are removed: netsh
  ; does not replace, it adds others with the same name.
  StrCpy $R0 'advfirewall firewall delete rule name="${RULE_NAME}"'
  Call RunNetsh
  StrCpy $R0 'advfirewall firewall delete rule name="${PHONE_RULE_NAME}"'
  Call RunNetsh
  StrCpy $R0 'advfirewall firewall delete rule name="${OLD_RULE_NAME}"'
  Call RunNetsh
  StrCpy $R0 'advfirewall firewall delete rule name="${OLD_PHONE_RULE_NAME}"'
  Call RunNetsh
  StrCpy $R2 0
  ; The same scope as the mDNS rule Windows ships with.
  !insertmacro AddRule "${RULE_NAME}" "${RULE_TEXT}" UDP 5353
  !insertmacro AddRule "${PHONE_RULE_NAME}" "${PHONE_RULE_TEXT}" TCP ${PHONE_PORT}
  !insertmacro AddRule "${PHONE_RULE_NAME}" "${PHONE_RULE_TEXT}" UDP ${PHONE_PORT}
  StrCpy $0 $R2
  ${If} $0 != 0
    DetailPrint "$(RuleFailed)"
    MessageBox MB_OK|MB_ICONEXCLAMATION "$(RuleFailedBox)" /SD IDOK
  ${EndIf}
FunctionEnd

Function AddCamera
  DetailPrint "$(CameraAdding)"
  StrCpy $R0 '/s "$INSTDIR\${CAMERA_DLL}"'
  Call RunRegsvr32
  ${If} $0 != 0
    DetailPrint "$(CameraFailed)"
    MessageBox MB_OK|MB_ICONEXCLAMATION "$(CameraFailedBox)" /SD IDOK
  ${EndIf}
FunctionEnd

Function LaunchApp
  ; Through Explorer: that way the app starts as the user of the session and
  ; not with the administrator rights of the installer.
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\${APP_EXE}"'
FunctionEnd

; What the app asks for when it updates itself: /S /RELAUNCH. Without windows
; there is no last page with its box to open the app, so it is opened here.
Function .onInstSuccess
  ${If} ${Silent}
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/RELAUNCH" $R1
    ${IfNot} ${Errors}
      Call LaunchApp
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "-Application"
  SetRegView 64
  SetShellVarContext ${CONTEXT}
  Call CloseRunningApp

  SetOutPath "$INSTDIR"
  File "${EXE}"
  Call RemoveCamera
  File "${CAMERA}"
  ; The license of the app and the ones of what it carries (tools\release\licenses.py).
  File "LICENSE.txt"
  File "THIRD-PARTY-NOTICES.txt"
  WriteUninstaller "$INSTDIR\${UNINSTALLER}"
  Delete "${OLD_SHORTCUT}"
  CreateShortcut "${SHORTCUT}" "$INSTDIR\${APP_EXE}"

  ; The language chosen here: the app opens in it unless its configuration
  ; says otherwise (src\i18n.rs), and the uninstaller uses it too.
  ${If} $LANGUAGE == ${LANG_SPANISHINTERNATIONAL}
    StrCpy $0 "es"
  ${ElseIf} $LANGUAGE == ${LANG_JAPANESE}
    StrCpy $0 "ja"
  ${Else}
    StrCpy $0 "en"
  ${EndIf}
  WriteRegStr ${ROOT} "${APP_KEY}" "${LANGUAGE_VALUE}" "$0"
  WriteRegStr ${ROOT} "${APP_KEY}" "${MUI_LANGDLL_REGISTRY_VALUENAME}" "$LANGUAGE"

  ; Windows list of installed programs.
  WriteRegStr ${ROOT} "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr ${ROOT} "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr ${ROOT} "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr ${ROOT} "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr ${ROOT} "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\${UNINSTALLER}"'
  WriteRegStr ${ROOT} "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\${UNINSTALLER}" /S'
  WriteRegDWORD ${ROOT} "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD ${ROOT} "${UNINSTALL_KEY}" "NoRepair" 1
!ifdef PUBLISHER
  WriteRegStr ${ROOT} "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
!endif
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD ${ROOT} "${UNINSTALL_KEY}" "EstimatedSize" "$0"

  Call AddFirewallRules
  Call AddCamera
SectionEnd

; --------------------------------------------------------- Uninstallation

Function un.onInit
  SetRegView 64
  ; The language that was chosen when installing.
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext ${CONTEXT}
  Call un.CloseRunningApp

  DetailPrint "$(RuleRemoving)"
  StrCpy $R0 'advfirewall firewall delete rule name="${RULE_NAME}"'
  Call un.RunNetsh
  StrCpy $R0 'advfirewall firewall delete rule name="${PHONE_RULE_NAME}"'
  Call un.RunNetsh

  DetailPrint "$(CameraRemoving)"
  StrCpy $R0 '/s /u "$INSTDIR\${CAMERA_DLL}"'
  Call un.RunRegsvr32
  Call un.RemoveCamera

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "${SHORTCUT}"
  Delete "$INSTDIR\${UNINSTALLER}"
  RMDir /REBOOTOK "$INSTDIR"
  DeleteRegKey ${ROOT} "${UNINSTALL_KEY}"
  DeleteRegKey ${ROOT} "${APP_KEY}"

  ; Start with Windows: it is removed only if it points to this installation
  ; (the command starts with the path of the executable in quotes). It is the
  ; entry of the user who uninstalls; the configuration and the photos are
  ; left as they are.
  ReadRegStr $0 HKCU "${RUN_KEY}" "${RUN_VALUE}"
  StrCpy $1 '"$INSTDIR\${APP_EXE}"'
  StrLen $2 $1
  StrCpy $3 $0 $2
  ${If} $3 == $1
    DeleteRegValue HKCU "${RUN_KEY}" "${RUN_VALUE}"
    DeleteRegValue HKCU "${APPROVED_KEY}" "${RUN_VALUE}"
  ${EndIf}
SectionEnd
