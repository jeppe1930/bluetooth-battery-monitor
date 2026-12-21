"""Gemensam strukturerad (JSON) logger. Råa print-anrop används inte i övrig kod."""

import json
import logging
import logging.handlers
import os
import sys
from pathlib import Path

_RESERVED = set(logging.LogRecord("", 0, "", 0, "", (), None).__dict__) | {"message", "asctime"}


class JsonFormatter(logging.Formatter):
    def format(self, record: logging.LogRecord) -> str:
        data = {
            "ts": self.formatTime(record, "%Y-%m-%dT%H:%M:%S"),
            "level": record.levelname.lower(),
            "msg": record.getMessage(),
        }
        for key, value in record.__dict__.items():
            if key not in _RESERVED:
                data[key] = value
        if record.exc_info:
            data["error"] = self.formatException(record.exc_info)
        return json.dumps(data, ensure_ascii=False, default=str)


def log_dir() -> Path:
    base = os.environ.get("LOCALAPPDATA") or str(Path.home() / ".local" / "share")
    path = Path(base) / "bluetooth-battery-monitor"
    path.mkdir(parents=True, exist_ok=True)
    return path


def setup_logging() -> logging.Logger:
    logger = logging.getLogger("btbattery")
    if logger.handlers:
        return logger
    logger.setLevel(os.environ.get("BTBATTERY_LOG_LEVEL", "INFO").upper())
    formatter = JsonFormatter()

    file_handler = logging.handlers.RotatingFileHandler(
        log_dir() / "app.log", maxBytes=512_000, backupCount=3, encoding="utf-8"
    )
    file_handler.setFormatter(formatter)
    logger.addHandler(file_handler)

    # pythonw.exe saknar stderr
    if sys.stderr is not None:
        stream = logging.StreamHandler(sys.stderr)
        stream.setFormatter(formatter)
        logger.addHandler(stream)
    return logger


def get_logger(name: str) -> logging.Logger:
    return logging.getLogger(f"btbattery.{name}")
