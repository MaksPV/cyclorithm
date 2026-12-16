# Интеграции

## HTTP-сервер {#http-server}

Готовый сервер `cyclo-serve` (крейт `cyclorithm-serve`) работает без
файловой системы и состояния. Он принимает исходник расписания в теле
запроса и возвращает список событий за окно:

```console
$ cyclo-serve
$ curl -sS -X POST 127.0.0.1:8080/run \
    -H 'Content-Type: application/json' \
    -d '{
      "code": "schedule \"T\" { point B { actions = [ring]; } cycle DAY duration = 24h { 12h: B.ring(); } root_cycle start_time = \"2026-01-01T00:00:00\", duration = 24h { 0h: DAY(); } }",
      "params": {"start": "2026-01-05", "end": "+2d"}
    }'
[{"time":"2026-01-05T12:00:00","action":"ring","point":"B","point_attrs":{},"action_attrs":{}},
 {"time":"2026-01-06T12:00:00","action":"ring","point":"B","point_attrs":{},"action_attrs":{}}]
```

- `POST /run` — тело `{"code": "...", "params": {"start": "...", "end": "...", "libs"?: {путь: текст}}}`.
  Даты — те же короткие формы, что у CLI, `libs` заменяет файлы для `use`.
  Успех — `200` и JSON-массив событий (формат — [вывод](../reference/output.md)).
- `GET /health` — `200 ok`.
- Ошибки: кривой JSON, неверные поля или типы, тело больше 8 МиБ —
  `400`/`413` и `{"error": "..."}`; ошибка языка или даты — `422`
  с текстом как в stderr CLI.
- Порт — `CYCLO_PORT` (дефолт `8080`); `cyclo-serve --healthcheck` проверяет
  `/health` (используется в `HEALTHCHECK` образа).

Сборка и запуск в Docker (образ совместим с Podman):

```console
$ docker build -t cyclo-serve:local .
$ docker run -d --name cyclo-serve -p 127.0.0.1:8080:8080 cyclo-serve:local
```

## WASM-плейграунд

В [редакторе расписаний](https://makspv.github.io/cyclorithm-playground/)
можно рассчитать расписание прямо в браузере и посмотреть события на
временной шкале или в таблице. Редактор вызывает
`run_schedule(src, start, end, libs)` через WebAssembly. Он подсвечивает
место синтаксической ошибки и показывает сообщения об остальных ошибках
без привязки к строкам. [Репозиторий редактора](https://github.com/MaksPV/cyclorithm-playground).

## cyclo-agent

[cyclo-agent](https://github.com/MaksPV/cyclo-agent) запускает по расписанию
из файла `.cyclo` проверки, резервное копирование и скрипты. Он сохраняет
историю запусков в SQLite. В веб-интерфейсе можно посмотреть графики и
изменить расписание. Агент распространяется как один исполняемый файл
для `x86_64`, `aarch64`, `armv7` и Android/Termux.

Агент запускает одно расписание. Другие файлы `.cyclo` можно подключить
через `use`. Параметры задачи записываются как атрибуты действия `fire`
и попадают в поле `action_attrs`:

```cyclo
0m: JOB.fire() {"cmd": "/bin/echo", "args": ["backup"], "tags": ["backup"], "timeout_s": 1800};
```

У каждого типа задачи свой набор полей:

- `exec` использует `cmd` и `args`.
- `http` использует `check`, `url` и `expect`.
- `tcp` использует `check`, `host` и `port`.

У всех типов есть общие поля `tags` и `timeout_s`. Описания полей приведены
в [документации агента](https://github.com/MaksPV/cyclo-agent).
