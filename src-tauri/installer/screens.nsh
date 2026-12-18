; The installer: one window without wizard pages. Install, progress, open.
; The uninstaller looks the same. Sizes are for 96 DPI and grow with the screen.

!include nsDialogs.nsh
!include WinMessages.nsh

!define W 420
!define H 430
!define PAPER 0xFAFAF8
!define INK 0x16181D
!define SOFT 0x5C616B

InstallColors 071D49 E8EBEF
InstProgressFlags smooth colored
AutoCloseWindow true
ShowInstDetails nevershow
ShowUninstDetails nevershow
!define MUI_CUSTOMFUNCTION_GUIINIT SizeWindow
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.SizeWindow

Var Dpi
Var Page
Var Target
Var Item
Var FontTitle
Var FontText
Var DesktopBox        ; check box
Var DesktopState
Var DeleteAppDataCheckbox
Var DeleteAppDataCheckboxState

!macro Place hwnd x y w h
  StrCpy $Target ${hwnd}
  Push $0
  Push $1
  Push $2
  Push $3
  IntOp $0 ${x} * $Dpi
  IntOp $0 $0 / 96
  IntOp $1 ${y} * $Dpi
  IntOp $1 $1 / 96
  IntOp $2 ${w} * $Dpi
  IntOp $2 $2 / 96
  IntOp $3 ${h} * $Dpi
  IntOp $3 $3 / 96
  System::Call 'user32::SetWindowPos(p $Target, p 0, i r0, i r1, i r2, i r3, i 0x14)'
  Pop $3
  Pop $2
  Pop $1
  Pop $0
!macroend
!define Place "!insertmacro Place"

!macro Text text y h font color
  ${NSD_CreateLabel} 0 0 10 10 "${text}"
  Pop $Item
  ${NSD_AddStyle} $Item ${SS_CENTER}
  ${Place} $Item 20 ${y} 380 ${h}
  SendMessage $Item ${WM_SETFONT} ${font} 1
  SetCtlColors $Item ${color} ${PAPER}
!macroend
!define Text "!insertmacro Text"

!macro Screens UN

; Makes the window one quiet sheet: no header, no lines, no Back, Next and Cancel.
Function ${UN}SizeWindow
  System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .r0'
  ${If} $0 < 96
    StrCpy $0 96
  ${EndIf}
  StrCpy $Dpi $0

  ; The title bar and the frame come on top of the size of the sheet.
  System::Call '*(i 0, i 0, i 0, i 0) p .r1'
  IntOp $2 ${W} * $Dpi
  IntOp $2 $2 / 96
  IntOp $3 ${H} * $Dpi
  IntOp $3 $3 / 96
  System::Call '*$1(i 0, i 0, i r2, i r3)'
  System::Call 'user32::GetWindowLongW(p $HWNDPARENT, i -16) i .r4'
  System::Call 'user32::GetWindowLongW(p $HWNDPARENT, i -20) i .r5'
  System::Call 'user32::AdjustWindowRectExForDpi(p r1, i r4, i 0, i r5, i $Dpi)'
  System::Call '*$1(i .r2, i .r3, i .r4, i .r5)'
  IntOp $4 $4 - $2
  IntOp $5 $5 - $3
  ; The middle of the part of the screen that the taskbar leaves free
  System::Call 'user32::SystemParametersInfoW(i 48, i 0, p r1, i 0)'
  System::Call '*$1(i .r2, i .r3, i .r6, i .r7)'
  System::Free $1
  IntOp $2 $2 + $6
  IntOp $2 $2 - $4
  IntOp $2 $2 / 2
  IntOp $3 $3 + $7
  IntOp $3 $3 - $5
  IntOp $3 $3 / 2
  System::Call 'user32::SetWindowPos(p $HWNDPARENT, p 0, i r2, i r3, i r4, i r5, i 0x14)'
  SetCtlColors $HWNDPARENT "" ${PAPER}

  !insertmacro HideItem 1028
  !insertmacro HideItem 1256
  !insertmacro HideItem 1034
  !insertmacro HideItem 1035
  !insertmacro HideItem 1036
  !insertmacro HideItem 1037
  !insertmacro HideItem 1038
  !insertmacro HideItem 1039
  !insertmacro HideItem 1045
  !insertmacro HideItem 1046
  ; Next stays for the Enter key and for screen readers, outside the sheet.
  ; Back and Cancel go there too, because the installer shows them again by itself.
  GetDlgItem $0 $HWNDPARENT 1
  ${Place} $0 -300 10 100 30
  GetDlgItem $0 $HWNDPARENT 2
  ${Place} $0 -300 10 100 30
  GetDlgItem $0 $HWNDPARENT 3
  ${Place} $0 -300 10 100 30
  GetDlgItem $0 $HWNDPARENT 1018
  ${Place} $0 0 0 ${W} ${H}

  IntOp $0 -26 * $Dpi
  IntOp $0 $0 / 96
  System::Call 'gdi32::CreateFontW(i r0, i 0, i 0, i 0, i 600, i 0, i 0, i 0, i 1, i 0, i 0, i 5, i 0, w "Segoe UI") p .r1'
  StrCpy $FontTitle $1
  IntOp $0 -14 * $Dpi
  IntOp $0 $0 / 96
  System::Call 'gdi32::CreateFontW(i r0, i 0, i 0, i 0, i 400, i 0, i 0, i 0, i 1, i 0, i 0, i 5, i 0, w "Segoe UI") p .r1'
  StrCpy $FontText $1
FunctionEnd

; An empty sheet with the icon
Function ${UN}Sheet
  nsDialogs::Create 1018
  Pop $Page
  SetCtlColors $Page "" ${PAPER}
  ${NSD_CreateIcon} 0 0 10 10 ""
  Pop $Item
  ${Place} $Item 174 54 72 72
  SetCtlColors $Item "" ${PAPER}
  IntOp $0 72 * $Dpi
  IntOp $0 $0 / 96
  InitPluginsDir
  File "/oname=$PLUGINSDIR\app.ico" "${TAURIDIR}\installer\app.ico"
  System::Call 'user32::LoadImageW(p 0, w "$PLUGINSDIR\app.ico", i 1, i r0, i r0, i 0x10) p .r1'
  SendMessage $Item 0x0170 $1 0 ; STM_SETICON
FunctionEnd

; The size of the button picture that fits the screen, on the stack
Function ${UN}Scale
  ${If} $Dpi <= 96
    Push 100
  ${ElseIf} $Dpi <= 120
    Push 125
  ${ElseIf} $Dpi <= 144
    Push 150
  ${ElseIf} $Dpi <= 168
    Push 175
  ${Else}
    Push 200
  ${EndIf}
FunctionEnd

!macroend

!macro HideItem id
  GetDlgItem $0 $HWNDPARENT ${id}
  ShowWindow $0 ${SW_HIDE}
!macroend

; A navy button. Clicking it is the same as Next.
!macro Button UN name
  Call ${UN}Scale
  Pop $0
  File "/oname=$PLUGINSDIR\${name}-100.bmp" "${TAURIDIR}\installer\${name}-100.bmp"
  File "/oname=$PLUGINSDIR\${name}-125.bmp" "${TAURIDIR}\installer\${name}-125.bmp"
  File "/oname=$PLUGINSDIR\${name}-150.bmp" "${TAURIDIR}\installer\${name}-150.bmp"
  File "/oname=$PLUGINSDIR\${name}-175.bmp" "${TAURIDIR}\installer\${name}-175.bmp"
  File "/oname=$PLUGINSDIR\${name}-200.bmp" "${TAURIDIR}\installer\${name}-200.bmp"
  StrCpy $2 "$PLUGINSDIR\${name}-$0.bmp"
  ${NSD_CreateBitmap} 0 0 10 10 ""
  Pop $Item
  ${Place} $Item 110 240 200 42
  IntOp $0 200 * $Dpi
  IntOp $0 $0 / 96
  IntOp $1 42 * $Dpi
  IntOp $1 $1 / 96
  System::Call 'user32::LoadImageW(p 0, w r2, i 0, i r0, i r1, i 0x10) p .r3'
  SendMessage $Item ${STM_SETIMAGE} ${IMAGE_BITMAP} $3
  ${NSD_OnClick} $Item ${UN}PressNext
  ; A hand, like on every other button
  System::Call 'user32::LoadCursorW(p 0, i 32649) p .r0'
  System::Call 'user32::SetClassLongW(p $Item, i -12, i r0)'
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $HWNDPARENT 0x0401 1 0
  EnableWindow $0 1
!macroend

!insertmacro Screens ""
!insertmacro Screens "un."

Function PressNext
  Pop $0
  SendMessage $HWNDPARENT ${WM_COMMAND} 1 0
FunctionEnd
Function un.PressNext
  Pop $0
  SendMessage $HWNDPARENT ${WM_COMMAND} 1 0
FunctionEnd

; ---------- 1. Install ----------
Page custom StartPage StartLeave

Function StartPage
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
  Call Sheet
  ReadRegStr $ExistingVersion SHCTX "${UNINSTKEY}" "DisplayVersion"
  ${Text} "${PRODUCTNAME}" 140 38 $FontTitle ${INK}
  ${If} $ExistingVersion == ""
    ${Text} "Snips, recordings and guides in one place" 182 24 $FontText ${SOFT}
    !insertmacro Button "" install
    ${NSD_CreateCheckbox} 0 0 10 10 "Add a desktop shortcut"
    Pop $DesktopBox
    ${Place} $DesktopBox 128 298 170 24
    SendMessage $DesktopBox ${WM_SETFONT} $FontText 1
    SetCtlColors $DesktopBox ${INK} ${PAPER}
    ${NSD_Check} $DesktopBox
    ${NSD_CreateLink} 0 0 10 10 "Change folder"
    Pop $Item
    ${NSD_AddStyle} $Item ${SS_CENTER}
    ${Place} $Item 165 386 90 22
    SendMessage $Item ${WM_SETFONT} $FontText 1
    SetCtlColors $Item ${SOFT} ${PAPER}
    ${NSD_OnClick} $Item ChangeFolder
  ${Else}
    ${If} $ExistingVersion == "${VERSION}"
      ${Text} "Version ${VERSION} is already installed" 182 24 $FontText ${SOFT}
      !insertmacro Button "" again
    ${Else}
      ${Text} "Replaces version $ExistingVersion with ${VERSION}" 182 24 $FontText ${SOFT}
      !insertmacro Button "" update
    ${EndIf}
    ${Text} "Your snips and settings stay." 298 24 $FontText ${SOFT}
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function StartLeave
  ${If} $ExistingVersion == ""
    ${NSD_GetState} $DesktopBox $DesktopState
  ${EndIf}
FunctionEnd

Function ChangeFolder
  Pop $0
  nsDialogs::SelectFolderDialog "Where should ${PRODUCTNAME} go?" "$INSTDIR"
  Pop $0
  ${If} $0 != error
    ${GetFileName} $0 $1
    ${If} $1 != "${PRODUCTNAME}"
      StrCpy $0 "$0\${PRODUCTNAME}"
    ${EndIf}
    StrCpy $INSTDIR $0
  ${EndIf}
FunctionEnd

; Needed by the shortcut code of the template. Never shown.
!define MUI_PAGE_CUSTOMFUNCTION_PRE Skip
!insertmacro MUI_PAGE_STARTMENU Application $AppStartMenuFolder

; ---------- 2. Progress ----------
!macro Progress UN text
  FindWindow $Page "#32770" "" $HWNDPARENT
  ${Place} $Page 0 0 ${W} ${H}
  SetCtlColors $Page "" ${PAPER}
  GetDlgItem $0 $Page 1016
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $Page 1027
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $Page 1006
  ShowWindow $0 ${SW_HIDE}
  ; The bar: thin, flat, navy
  GetDlgItem $0 $Page 1004
  System::Call 'uxtheme::SetWindowTheme(p r0, w " ", w " ")'
  System::Call 'user32::SetWindowLongW(p r0, i -20, i 0)'
  SendMessage $0 0x0409 0 0x491D07 ; PBM_SETBARCOLOR, as blue green red
  SendMessage $0 0x2001 0 0xEFEBE8 ; PBM_SETBKCOLOR
  ${Place} $0 110 259 200 4

  ; The same icon and words as before, in the same place
  InitPluginsDir
  File "/oname=$PLUGINSDIR\app.ico" "${TAURIDIR}\installer\app.ico"
  IntOp $1 72 * $Dpi
  IntOp $1 $1 / 96
  System::Call 'user32::LoadImageW(p 0, w "$PLUGINSDIR\app.ico", i 1, i r1, i r1, i 0x10) p .r2'
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "", i 0x50000203, i 0, i 0, i 9, i 9, p $Page, p 0, p 0, p 0) p .r3'
  ${Place} $3 174 54 72 72
  SetCtlColors $3 "" ${PAPER}
  SendMessage $3 0x0170 $2 0
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "${PRODUCTNAME}", i 0x50000001, i 0, i 0, i 9, i 9, p $Page, p 0, p 0, p 0) p .r3'
  ${Place} $3 20 140 380 38
  SendMessage $3 ${WM_SETFONT} $FontTitle 1
  SetCtlColors $3 ${INK} ${PAPER}
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "${text}", i 0x50000001, i 0, i 0, i 9, i 9, p $Page, p 0, p 0, p 0) p .r3'
  ${Place} $3 20 182 380 24
  SendMessage $3 ${WM_SETFONT} $FontText 1
  SetCtlColors $3 ${SOFT} ${PAPER}
!macroend

!define MUI_PAGE_CUSTOMFUNCTION_SHOW ProgressShow
!insertmacro MUI_PAGE_INSTFILES
Function ProgressShow
  !insertmacro Progress "" "Installing"
FunctionEnd

; ---------- 3. Ready ----------
Page custom ReadyPage ReadyLeave

Function ReadyPage
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
  ${If} $DesktopState = 1
    Call CreateOrUpdateDesktopShortcut
  ${EndIf}
  Call Sheet
  ${Text} "Ready to use" 140 38 $FontTitle ${INK}
  ${Text} "Press Alt + Shift + S anywhere to take a snip" 182 24 $FontText ${SOFT}
  !insertmacro Button "" open
  nsDialogs::Show
FunctionEnd

Function ReadyLeave
  Call RunMainBinary
FunctionEnd

; ---------- Remove ----------
UninstPage custom un.ConfirmPage un.ConfirmLeave

Function un.ConfirmPage
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
  Call un.Sheet
  ${Text} "Remove ${PRODUCTNAME}?" 140 38 $FontTitle ${INK}
  ${Text} "You can install it again at any time." 182 24 $FontText ${SOFT}
  !insertmacro Button "un." remove
  ${NSD_CreateCheckbox} 0 0 10 10 "Also delete my snips, videos and guides"
  Pop $DeleteAppDataCheckbox
  ${Place} $DeleteAppDataCheckbox 80 298 270 24
  SendMessage $DeleteAppDataCheckbox ${WM_SETFONT} $FontText 1
  SetCtlColors $DeleteAppDataCheckbox ${INK} ${PAPER}
  ${If} $DeleteAppDataCheckboxState = 1
    ${NSD_Check} $DeleteAppDataCheckbox
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function un.ConfirmLeave
  ${NSD_GetState} $DeleteAppDataCheckbox $DeleteAppDataCheckboxState
FunctionEnd

!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.ProgressShow
!insertmacro MUI_UNPAGE_INSTFILES
Function un.ProgressShow
  !insertmacro Progress "un." "Removing"
FunctionEnd

UninstPage custom un.DonePage

Function un.DonePage
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
  Call un.Sheet
  ${Text} "Removed" 140 38 $FontTitle ${INK}
  ${If} $DeleteAppDataCheckboxState = 1
    ${Text} "Your snips, videos and guides are deleted too." 182 24 $FontText ${SOFT}
  ${Else}
    ${Text} "Your snips, videos and guides are still on this PC." 182 24 $FontText ${SOFT}
  ${EndIf}
  !insertmacro Button "un." close
  nsDialogs::Show
FunctionEnd

; ---------- Closing the running app ----------
; Asks the app to save and close, so that nobody sees a question about it.
!macro CloseApp UN
  nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
  Pop $0
  ${If} $0 = 0
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
    StrCpy $1 0
    ${Do}
      Sleep 200
      IntOp $1 $1 + 1
      nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
      Pop $0
      ${IfThen} $0 <> 0 ${|} ${ExitDo} ${|}
    ${LoopUntil} $1 > 25
    ${If} $0 = 0
      nsis_tauri_utils::KillProcessCurrentUser "${MAINBINARYNAME}.exe"
      Pop $0
      Sleep 500
    ${EndIf}
  ${EndIf}
!macroend
!macro NSIS_HOOK_PREINSTALL
  !insertmacro CloseApp ""
!macroend
!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro CloseApp "un."
!macroend
!macro NSIS_HOOK_POSTUNINSTALL
  SetAutoClose true
!macroend
