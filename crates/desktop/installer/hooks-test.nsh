!macro TEST_INSTALL_CHECK_TARGET
  ${If} $INSTDIR != "E:\实验\4"
    SetErrorLevel 6
    Quit
  ${EndIf}
  System::Call 'kernel32::GetFileAttributesW(w "E:\实验") i.r0'
  IntOp $1 $0 & 0x410
  ${If} $0 = -1
  ${OrIf} $1 <> 0x10
    SetErrorLevel 6
    Quit
  ${EndIf}
  System::Call 'kernel32::GetFileAttributesW(w "E:\实验\4") i.r0'
  ${If} $0 <> -1
    IntOp $1 $0 & 0x410
    ${If} $1 <> 0x10
      SetErrorLevel 6
      Quit
    ${EndIf}
  ${EndIf}
!macroend

!macro TEST_INSTALL_CHECK_MARKER
  ClearErrors
  FileOpen $0 "$INSTDIR\TEST-INSTALLATION.txt" r
  ${If} ${Errors}
    SetErrorLevel 7
    Quit
  ${EndIf}
  FileRead $0 $1
  FileClose $0
  ${If} $1 != "cn.feichang.mathbank.test$\r$\n"
    SetErrorLevel 7
    Quit
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro TEST_INSTALL_CHECK_TARGET
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ClearErrors
  FileOpen $0 "$INSTDIR\TEST-INSTALLATION.txt" w
  ${If} ${Errors}
    SetErrorLevel 8
    Abort
  ${EndIf}
  FileWrite $0 "cn.feichang.mathbank.test$\r$\nPrototype only. Business migration is incomplete.$\r$\nUser data: test-data. Keep user data on uninstall.$\r$\n"
  FileClose $0
  ${If} ${Errors}
    SetErrorLevel 8
    Abort
  ${EndIf}
  !insertmacro TEST_INSTALL_CHECK_MARKER
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro TEST_INSTALL_CHECK_TARGET
  !insertmacro TEST_INSTALL_CHECK_MARKER
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$INSTDIR\TEST-INSTALLATION.txt"
!macroend
