; What Bloop wrote for this person goes with it. During an update the new one would only
; write it again.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "Software\Classes\*\shell\Bloop.Send"
    DeleteRegKey HKCU "Software\Classes\Directory\shell\Bloop.Send"
    DeleteRegKey HKCU "Software\Classes\CLSID\{6F1B7C0E-52A7-4F0E-9D53-B1009F11E5A1}"
  ${EndIf}
!macroend
