from .logger import setup_logging


def main() -> None:
    setup_logging()
    from .tray import TrayApp

    TrayApp().run()


if __name__ == "__main__":
    main()
