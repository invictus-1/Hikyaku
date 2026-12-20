"""Exercise the embedded page in headless Chromium. No live host, clipboard or Explorer."""
from pathlib import Path
from playwright.sync_api import sync_playwright


def page_source():
    html = Path("ui/index.html").read_text(encoding="utf8")
    for key, file in [("CSS", "ui/app.css"), ("SCENE", "assets/scene.svg"), ("SCRIPT", "ui/app.js")]:
        data = Path(file).read_text(encoding="utf8")
        if key == "SCRIPT":
            data = "window.ipc={postMessage:()=>{}};\n" + data
        html = html.replace("@" + key + "@", data)
    return html


def exercise(page, theme):
    key = page.keyboard.press
    def receive(message):
        page.evaluate("v => window.receive(v)", message)

    def active():
        return page.evaluate("document.activeElement.id")

    def tab_to(target):
        for _ in range(30):
            if active() == target:
                return
            key("Tab")
        raise AssertionError(f"Cannot tab to {target}")

    def fits(selector):
        assert page.locator(selector).evaluate("e => e.scrollWidth <= e.clientWidth + 1"), selector

    page.set_content(page_source())
    receive(dict(init=["BLAKE3", "SHA-256"], args=[], cores=8, theme="pine"))
    tab_to("gear")
    key("Enter")
    assert page.get_by_role("dialog", name="Settings").is_visible()
    for _ in range(["pine", "dusk", "snow"].index(theme)):
        key("Tab")
    key("Enter")
    assert page.get_by_role("button", name=theme.title(), pressed=True).count() == 1
    fits("#settings")
    tab_to("updatesOpen")
    key("Enter")
    assert page.get_by_role("dialog", name="Check for updates").is_visible()
    fits("#updates")
    key("Escape")
    assert active() == "updatesOpen"
    key("Escape")
    assert active() == "gear"
    receive(dict(add=[r"D:\example.txt"]))
    receive(dict(dest=r"D:\target"))
    fits("#home")
    tab_to("go")
    key("Shift+Tab")
    assert active() == "enqueue"
    key("Tab")
    key("Enter")
    assert active() == "pause"
    stats = dict(phase=["example", "Copying"], offset=0, rows=[], bytes=10, total=100,
                 checked=0, count=1, success=0, skipped=0, failed=0, workers=1, size=0, reused=0)
    receive(dict(stats=stats))
    fits("#progress")
    bar = page.get_by_role("progressbar", name="Transfer progress")
    assert float(bar.get_attribute("aria-valuenow")) == 5
    key("Space")
    assert page.get_by_role("button", name="Resume").is_visible()
    key("Space")
    key("Tab")
    assert active() == "cancel"
    key("Enter")
    assert page.get_by_role("dialog").is_visible()
    key("Escape")
    assert active() == "cancel"
    receive(dict(done=True, clean=True))
    receive(dict(stats=dict(stats, bytes=100, checked=100, success=1)))
    assert active() == "again"
    assert page.locator("#announcement").text_content() == "Transfer complete"
    assert float(bar.get_attribute("aria-valuenow")) == 100
    key("Enter")
    assert active() == "files"


if __name__ == "__main__":
    with sync_playwright() as pw:
        browser = pw.chromium.launch(headless=True)
        print("Chromium", browser.version)
        for scale in (1, 1.5, 2):
            for theme in ("pine", "dusk", "snow"):
                for width, height in [(650, 530), (774, 584)]:
                    page = browser.new_page(viewport=dict(width=width, height=height),
                                            device_scale_factor=scale, offline=True,
                                            reduced_motion="reduce")
                    errors = []
                    page.on("pageerror", lambda error: errors.append(str(error)))
                    exercise(page, theme)
                    assert not errors, errors
                    page.close()
            print(f"{scale:.0%}, 3 themes, 2 window sizes passed")
        page = browser.new_page(viewport=dict(width=650, height=530),
                                forced_colors="active", offline=True)
        exercise(page, "pine")
        print("Forced colors passed")
        browser.close()
