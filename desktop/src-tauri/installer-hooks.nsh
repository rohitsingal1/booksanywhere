; Uninstalling the app keeps the server unless the user clearly asks to delete it:
; the Tally installed inside it and its licence activation would go too.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "Also delete the server, with the Tally installed in it and its users?$\r$\n$\r$\nIf Tally is activated there, surrender its licence in Tally first. Your company data folder is not touched.$\r$\n$\r$\nChoose No if you are updating or may come back." /SD IDNO IDNO keep_server
      nsExec::Exec '"$SYSDIR\wsl.exe" --unregister AnywhereForTally'
      Pop $0
    keep_server:
  ${EndIf}
!macroend
