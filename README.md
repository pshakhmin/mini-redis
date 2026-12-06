# mini-redis

Проектная работа по ОПР: простой Redis-совместимый сервер на Rust. Понимает
RESP-протокол (им можно пользоваться обычным `redis-cli`), хранит данные в
памяти и отдаёт HTTP-эндпоинт `/health` для проверки готовности.

## Что умеет

- RESP по TCP, порт `6379`: `PING`, `ECHO`, `SET` / `GET`, `DEL`, `EXISTS`,
  `INCR`, `TTL`, `TYPE`, `DBSIZE`, `FLUSHDB`.
- TTL: `SET key value EX 60` (секунды) или `PX 500` (миллисекунды).
- HTTP по порту `8080`: `GET /health` -> `200 ok`, `GET /` -> счётчик ключей.
- Данные живут в памяти: после перезапуска контейнера хранилище пустое.

## Быстрый старт

```bash
docker compose up -d --build
curl -i http://127.0.0.1:8080/health
docker compose ps
```

Проверить RESP без установленного `redis-cli`:

```bash
python3 - <<'PY'
import socket

s = socket.create_connection(("127.0.0.1", 6379))
for command in (b"SET hello world", b"GET hello", b"INCR counter", b"TTL hello"):
    s.sendall(b"*" + str(len(command.split())).encode() + b"\r\n" + b"".join(
        b"$" + str(len(part)).encode() + b"\r\n" + part + b"\r\n" for part in command.split()
    ))
    print(s.recv(1024))
s.sendall(b"*1\r\n$4\r\nQUIT\r\n")
s.close()
PY
```

С `redis-cli`:

```bash
redis-cli -p 6379 set hello world
redis-cli -p 6379 get hello
redis-cli -p 6379 incr counter
```

Остановить и убрать контейнер:

```bash
docker compose down
```

## Без Docker

```bash
cargo run --release
# в другом окне:
curl -i http://127.0.0.1:8080/health
```

## Настройки

| Переменная | По умолчанию | Значение |
|---|---|---|
| `REDIS_ADDR` | `0.0.0.0:6379` | адрес RESP-сервера |
| `HTTP_ADDR` | `0.0.0.0:8080` | адрес HTTP-сервера и `/health` |

## Тесты

```bash
cargo test
```

Покрыты разбор RESP (bulk-массивы, inline-команды, битые запросы), хранилище
(`SET`/`GET`/`DEL`, TTL, `INCR`) и выполнение команд.

## CI

`.github/workflows/ci.yml` на каждый push и pull request:

1. `cargo fmt --check` и `cargo clippy -D warnings`;
2. `cargo test`;
3. сборка образа под `linux/amd64` и `linux/arm64`;
4. публикация в GHCR только при push в `main` — теги `<sha>` и `latest`.

Образ: `ghcr.io/<owner>/<repo>:<sha>`.

## Контракт проектной работы

| Требование | Где |
|---|---|
| `Dockerfile`, сборка одной командой | `Dockerfile` |
| `compose.yaml`, поднимает всё целиком | `compose.yaml` |
| `GET /health` -> `200`, когда готов | `src/http.rs` |
| Порт наружу, приложение слушает `0.0.0.0` | `compose.yaml`, `REDIS_ADDR`/`HTTP_ADDR` |
| CI: lint -> тесты -> сборка amd64/arm64 -> публикация в GHCR с `main` | `.github/workflows/ci.yml` |
| README: что это и как проверить | этот файл |
| `.dockerignore` и `.gitignore` | в корне |
