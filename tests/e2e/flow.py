import sys
import time
from pathlib import Path

from playwright.sync_api import sync_playwright

url, exports, shots = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])


def last() -> str:
    return (exports / "fake.log").read_text().splitlines()[-1]


def expect(wanted: str) -> None:
    for _ in range(50):
        if (exports / "fake.log").exists() and last() == wanted:
            print("ok:", wanted)
            return
        time.sleep(0.1)
    raise SystemExit(f"Expected {wanted!r}, got {last()!r}")


def sign_in(page, name, password):
    page.goto(url)
    page.fill("[name=username]", name)
    page.fill("[name=password]", password)
    page.click("#login-form button")
    page.wait_for_selector("#lobby:not([hidden])")


def open_tally(page):
    page.wait_for_selector("#open:enabled")
    page.click("#open")
    page.wait_for_selector("canvas")
    time.sleep(6)


with sync_playwright() as p:
    browser = p.chromium.launch(args=["--no-sandbox"])
    desk = browser.new_page(viewport={"width": 1280, "height": 800})
    sign_in(desk, "rohit", "owner-pass-1234")
    desk.wait_for_selector("#install:not([hidden])", timeout=180_000)
    desk.click("#install")
    desk.wait_for_selector("canvas")
    for _ in range(10):
        time.sleep(4)
        if desk.is_visible("#lobby"):
            break
        desk.keyboard.press("Enter")
    open_tally(desk)
    desk.keyboard.type("Rohit GST 18%")
    for keys, wanted in (("Alt+g", "Alt+G"), ("Control+a", "Ctrl+A"), ("F8", "F8"), ("Escape", "Esc"),
                         ("F2", "exported"), ("F3", "company open")):  # fmt: skip
        desk.keyboard.press(keys)
        expect(f"{wanted}|Rohit GST 18%")
    desk.screenshot(path=shots / "desktop.png")

    # noVNC keeps its own mouse pointer in <body>, so <body> has to be part of the full screen.
    desk.click("#full")
    desk.wait_for_selector(":fullscreen body", timeout=5000)
    desk.click("#full")
    desk.wait_for_selector("#full:text-is('Full screen')", timeout=5000)

    phone = browser.new_context(**p.devices["Pixel 7"]).new_page()
    sign_in(phone, "asha", "staff-pass-1234")
    open_tally(phone)
    phone.tap("#keyboard")
    phone.keyboard.insert_text("Phonee")
    phone.keyboard.press("Backspace")
    phone.tap('#keys button:has-text("Go To")')
    expect("Alt+G|Phone")
    # Rohit holds the company file, so Asha must be refused.
    phone.tap('#keys button:text-is("F3")')
    expect("company LOCKED by someone else|Phone")
    phone.screenshot(path=shots / "phone.png")

    # Leaving and coming back keeps Tally running.
    desk.click("#back")
    open_tally(desk)
    desk.keyboard.press("F9")
    expect("F9|Rohit GST 18%")
    with desk.expect_download() as download:
        desk.click("#files-top")
        desk.click('a:text-is("report.txt")')
    assert "Rohit GST 18%" in Path(download.value.path()).read_text()
    desk.click("#files-close")

    # Force-closing one session leaves the other alone, and frees its locks.
    desk.click("#close")
    desk.click('#confirm button[value="yes"]')
    desk.wait_for_selector("#lobby:not([hidden])")
    time.sleep(2)
    phone.tap('#keys button:text-is("F3")')
    expect("company open|Phone")
    phone.tap('#keys button:text-is("Ctrl")')
    phone.evaluate("document.activeElement.blur()")
    phone.tap("#keyboard")
    phone.keyboard.insert_text("q")
    phone.wait_for_selector("#lobby:not([hidden])", timeout=20_000)
    print("All good.")
