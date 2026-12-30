# Mika · IntelliJ Platform

Локальное расширение для ветки 243. Сборка проверена с открытыми API платформы 243.28141.41 и Java 21. Совместимость с конкретным редактором подтверждается в нём отдельно.

## Установка из локального ZIP

В тестовой IDE открой **Settings → Plugins → ⚙ → Install Plugin from Disk** и выбери `mika-jetbrains.zip`. Для удаления открой **Installed → Mika Local Editor → Uninstall**. При необходимости перезапусти тестовую IDE.

1. Открой доверенный локальный проект. Выбери в Мике корень этого проекта и конкретный файл. Получи код подключения.
2. Оставь открытой одну вкладку с одним курсором. Выбери **Tools → Mika: Connect Active Editor**. Введи код в закрытом поле. В других проектах и после повторного подключения понадобится новый код.
3. Сверь продукт, номер сборки, модуль и привязанную конфигурацию запуска. Имена конфигураций показываются только при подтверждённой связи с модулем текущего файла. Аргументы команд, переменные окружения и данные источников БД не передаются.
4. Выбери найденное объявление или подсказку о тесте для перехода к строке. При индексации или отключённом модуле возможности ограничены. Новое чтение нужно после изменения версии, набора модулей или готовности индекса.
5. Для отключения выбери **Tools → Mika: Disconnect Editor**. Другое окно, проект, документ или конфигурация требуют новой пары.

Замена выделения ограничена чистым доступным для записи документом с одной областью и отключённым автоматическим сохранением при потере фокуса и бездействии. Включённые настройки автосохранения останутся прежними. Расширение использует одну команду отмены и не вызывает сохранение файла.

## Модули и пределы

Расширение запрашивает только активные дополнительные зависимости. Ни название IDE, ни расширение файла не подтверждают наличие поддержки языка. Имена тестов извлекаются из открытого текста и помогают с навигацией. Успешный запуск требует независимой проверки.

| Среда | Зависимость | Что проверять отдельно |
|---|---|---|
| IntelliJ IDEA | `com.intellij.modules.java`, `org.jetbrains.kotlin` | Java и Kotlin, JDK, одноимённые объявления разных модулей |
| PyCharm | `com.intellij.modules.python` | Активное окружение и отключённый модуль |
| WebStorm | `JavaScript` | JS и TS с разными файлами сборки и картами |
| Rider | `com.intellij.modules.rider` | Вкладка, проект, смена конфигурации и доступность серверной части |
| CLion | `com.intellij.modules.cidr.lang` | C и C++, активный профиль и собранный файл |
| GoLand | `org.jetbrains.plugins.go` | Два модуля и отмена запроса |
| PhpStorm | `com.jetbrains.php` | Обе версии интерпретатора и отключённый Xdebug |
| RustRover | `com.jetbrains.rust` | Версия крейта, пакет и конфигурация Cargo |
| DataGrip | `com.intellij.database` | Проектный SQL-файл и диалект, недоступные источники |

Во время паузы `com.intellij.modules.xdebugger` может сообщить строку, если позиция соответствует этому чистому файлу. Сведения не подтверждают сборку и не дают управления чужим процессом. Для Rider используется только передняя часть IntelliJ Platform. Компонента ReSharper здесь нет. При доступности SQL показан идентификатор языка PSI. Запросов, планов выполнения и доступа к боевой базе нет. Консоли, виртуальные документы и файлы вне одобренной папки не обслуживаются.

## Сборка

Нужны JDK 21, Gradle с поддержкой IntelliJ Platform Gradle Plugin 2.2.1 и локальная установка соответствующей ветки. В этом каталоге задай `MIKA_IDE_HOME` и выполни команды. Без локального пути Gradle получает IntelliJ IDEA Community 2024.3.7.1.

```powershell
$env:MIKA_IDE_HOME = "D:\IDE\idea"
gradle testAdapter buildPlugin
gradle verifyPlugin
```

ZIP появится в `build/distributions`. Проверку совместимости и испытания в настоящем редакторе повтори для каждой целевой среды. Собранный офлайн ZIP можно также получить через `package.py` из результата компиляции против уже имеющихся модульных API. Для переменной `MIKA_API` используй classpath JAR платформы 243, стандартной библиотеки Kotlin, Gson 2.11.0 и аннотаций JetBrains.

```powershell
kotlinc src/main/kotlin -language-version 2.0 -api-version 2.0 -jvm-target 21 -classpath $env:MIKA_API -Werror -d compiled.jar
python package.py compiled.jar
kotlinc src/main/kotlin src/test/kotlin -language-version 2.0 -api-version 2.0 -jvm-target 21 -classpath $env:MIKA_API -d tests.jar
$env:MIKA_TEST_JETBRAINS_CP = "$PWD\tests.jar;$env:MIKA_API"
java -cp $env:MIKA_TEST_JETBRAINS_CP mika.editor.BridgeTestKt
cargo test --locked -p mika-tools ide_bridge_jetbrains_contract -- --ignored
```

В тесте протокола используется временный файл и учебный редактор. Ни один тестовый класс не входит в устанавливаемый пакет.

## Контракты платформы

- [Совместимость и зависимости](https://plugins.jetbrains.com/docs/intellij/plugin-compatibility.html), [ветки и Java](https://plugins.jetbrains.com/docs/intellij/build-number-ranges.html)
- [Доверие к проекту](https://plugins.jetbrains.com/docs/intellij/trusted-projects.html) и [редактирование документа](https://plugins.jetbrains.com/docs/intellij/documents.html)
- [Конфигурации запуска](https://plugins.jetbrains.com/docs/intellij/execution.html)
- [Rider и ReSharper](https://plugins.jetbrains.com/docs/intellij/rider.html), [модуль БД DataGrip](https://plugins.jetbrains.com/docs/intellij/data-grip.html)
