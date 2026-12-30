# Mika · Visual Studio 2022

Внутрипроцессный компонент MEF для редактора Visual Studio 2022 17.14 x64. Версию ограничивает локальный VSIX. В пакете только расширение, описание и лицензия. Зависимости редактора поставляет Visual Studio.

## Сборка из корня репозитория

Нужны SDK .NET 8 с пакетами NuGet из проекта и Python 3.11 или новее. Сборка и тест контракта работают также на Linux. Публикация и установка не входят в сборку.

```powershell
dotnet build integrations/visualstudio/MikaBridge.csproj -c Release
dotnet run --project integrations/visualstudio/tests/SessionTests.csproj
python integrations/visualstudio/package.py
cargo test --locked -p mika-core ide_solution_change_invalidates_debug_target
cargo test --locked -p mika-tools ide_bridge_visual_studio_contract -- --ignored
```

Сценарий с Rust запускает только отдельную тестовую программу для .NET 8 и временный документ. Проверяются действующие `Connection` и `EditorSession`, обе стороны соединения, проверка версии, переход, подтверждённая замена, возврат изменённого текста в копию и сохранность файла на диске. Тестовый редактор подменяет интерфейс `IEditor`. Для проверки DTE, WPF и отмены нужен настоящий хост.

## Локальная установка

Используй `integrations/visualstudio/mika-visualstudio.vsix` и отдельный экземпляр Visual Studio 17.14 x64 с установленными компонентами нужного языка. При установке через VSIXInstaller выбери только тестовый экземпляр. Для удаления открой **Extensions → Manage Extensions → Installed**, выбери **Mika • Local editor** и **Uninstall**. Заверши обновление после закрытия тестового хоста.

1. Открой сохранённое локальное решение и файл проекта. Выбери в Мике каталог решения и этот файл.
2. Нажми **Mika** внизу редактора. Проверь полный путь к решению. Подтверди доверие к нему на один сеанс, введи одноразовый код и нажми **Подключить**. Настройки доверия Visual Studio остаются прежними.
3. Проверь проект, обе конфигурации и обе платформы в Мике. После переключения нужна новая пара. Для отключения нажми кнопку внизу вкладки.

Редактор показывает метки ошибок текущего снимка и возможные тесты C#, C и C++. При остановке в том же файле доступен фрагмент стека. Мика не выполняет выражения, не запускает тесты через DTE и не приравнивает показанный стек к проверке символов текущей сборки.

## Интерфейсы

- [MEF и DTE](https://learn.microsoft.com/en-us/visualstudio/extensibility/walkthrough-accessing-the-dte-object-from-an-editor-extension?view=vs-2022)
- [Расширения редактора](https://learn.microsoft.com/en-us/visualstudio/extensibility/language-service-and-editor-extension-points?view=vs-2022)
- [Конфигурация решения](https://learn.microsoft.com/en-us/dotnet/api/envdte80.solutionconfiguration2?view=visualstudiosdk-2022) и [кадр стека](https://learn.microsoft.com/en-us/dotnet/api/envdte90a.stackframe2?view=visualstudiosdk-2022)
- [Доверенные папки](https://learn.microsoft.com/en-us/visualstudio/ide/trust-settings?view=vs-2022)
- [Состав VSIX](https://learn.microsoft.com/en-us/visualstudio/extensibility/anatomy-of-a-vsix-package?view=vs-2022) и [схема манифеста](https://learn.microsoft.com/en-us/visualstudio/extensibility/vsix-extension-schema-2-0-reference?view=vs-2022)
