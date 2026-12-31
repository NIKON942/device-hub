; Доповнення до шаблону інсталятора Tauri. Автозапуск під час видалення прибирає сам шаблон.
; Назви мають збігатися з app/src/system.rs (RUN_NAME, HIDDEN) і папкою налаштувань.

!macro NSIS_HOOK_POSTINSTALL
  ; Автозапуск вмикає лише користувач. Якщо він уже є, ведемо його на встановлений файл.
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
  ${If} $R0 != ""
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --hidden'
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Налаштування видаляємо, лише якщо користувач позначив видалення даних. Під час оновлення - ніколи.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RmDir /r "$APPDATA\DeviceHub"
  ${EndIf}
!macroend
