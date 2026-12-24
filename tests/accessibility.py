"""Exercise the embedded page in headless Chromium. No live host, clipboard or Explorer."""
from pathlib import Path
from playwright.sync_api import sync_playwright


def page_source():
    html = Path("ui/index.html").read_text(encoding="utf8")
    words = '{"lang":"en","table":{},"en":' + Path("lang/en.json").read_text(encoding="utf8") + "}"
    html = html.replace("@WORDS@", words)
    for key, file in [("CSS", "ui/app.css"), ("SCENE", "assets/scene.svg"), ("SCRIPT", "ui/app.js")]:
        data = Path(file).read_text(encoding="utf8")
        if key == "SCRIPT":
            data = Path("ui/words.js").read_text(encoding="utf8") + data
            data = "window.messages=[];window.ipc={postMessage:s=>messages.push(JSON.parse(s))};\n" + data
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
    assert page.evaluate("messages.at(-1).cmd") == "refreshUpdates"
    state = dict(version="0.2.0", automatic=False, reminders=False, checked=0,
                 storageError="Unrecognized update settings. The saved record was left intact.")
    receive(dict(updates=state))
    assert page.get_by_role("alert").is_visible()
    assert page.locator("#autoCheck").is_disabled() and page.locator("#remind").is_disabled()
    fits("#updates")
    tab_to("checkNow")
    key("Enter")
    assert page.evaluate("messages.at(-1).cmd") == "check"
    receive(dict(updates=dict(state, checked=172800, latest="0.3.0", newer=True)))
    assert page.get_by_role("button", name="View release").is_visible()
    assert "0.3.0" in page.locator("#releaseStatus").inner_text()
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
    # A cut with many conflicts must allow keyboard review without accepting a move.
    page.locator("#shell").evaluate("e => e.value='auto'")
    src = [rf"D:\incoming\飛脚-{i}.txt" for i in range(24)]
    receive(dict(paste=src, dest=r"D:\out", cut=True, auto=True))
    assert page.evaluate("messages.at(-1).cmd") == "accept"
    receive(dict(accepted=True, policy="ask"))
    assert page.evaluate("messages.filter(m=>m.cmd==='start').at(-1).job.mode") == "move"
    rows = [dict(source=path, target=path.replace("incoming", "out"), existing=17, incoming=27)
            for path in src]
    receive(dict(collisions=rows, moving=True))
    dialog = page.get_by_role("dialog", name="24 files already exist")
    assert dialog.is_visible()
    assert dialog.get_attribute("aria-describedby") == "collisionInfo"
    assert "recovery copy" in page.locator("#collisionInfo").inner_text()
    assert page.evaluate("document.activeElement.dataset.choice") == "cancel"
    fits("#conflicts")
    key("Shift+Tab")
    assert active() == "duplicatesList"
    items = page.get_by_role("list", name="Files with matching names")
    assert items.get_by_role("listitem").count() == len(rows)
    key("End")
    assert items.evaluate("""async e => {
        for(let frame=0;frame<90;frame++){
            if(e.scrollTop + e.clientHeight >= e.scrollHeight - 1 && e.scrollTop > 0) return true;
            await new Promise(requestAnimationFrame);
        }
        return false;
    }"""), "End did not scroll to the final conflict"
    key("Escape")
    assert not dialog.is_visible()
    assert page.evaluate("messages.filter(m=>m.cmd==='resolve')") == [dict(cmd="resolve",choice="cancel")]
    receive(dict(done=True, error="Stopped"))
    receive(dict(stats=stats))
    assert page.locator("#announcement").text_content() == "Transfer stopped"
    assert active() == "again"
    key("Enter")
    receive(dict(jobs=[dict(id=f"1-{i}.job", job=dict(sources=[src[i]], destination=r"D:\out",
                           mode="copy", algorithm="BLAKE3", conflict="skip", workers=1),
                           files=1, completed=0, recheck=i==2) for i in range(3)]))
    buttons = page.locator("#joblist button")
    for i in range(3):
        button = buttons.nth(i)
        assert button.inner_text() == ("Recheck" if i == 2 else "Resume")
        label = button.evaluate("""e=>e.getAttribute('aria-labelledby').split(' ')
                                .map(id=>document.getElementById(id).textContent).join(' ')""")
        assert src[i] in label and "BLAKE3" in label and r"D:\out" in label
        assert page.get_by_role("button", name=label, exact=True).count() == 1
    key("Escape")

    tab_to("recovery")
    key("Enter")
    assert active() == "jobSearch"
    request = page.evaluate("messages.at(-1).request")
    route = "D:\\" + ("長いフォルダー名\\" * 32) + "final.txt"
    job = dict(sources=[route], destination=r"E:\out", mode="copy",
               algorithm="BLAKE3", conflict="skip", workers=1)
    receive(dict(jobs=[dict(id="21-1.job", job=job, files=2, completed=1, inspectable=True)],
                 request=request, older="20-1.job"))
    fits("#jobs")
    fits("#joblist")
    assert page.get_by_role("searchbox", name="Search loaded transfers").is_visible()
    assert page.get_by_role("combobox", name="Filter transfers").is_visible()
    for action in ("jobInspect0", "jobAction0"):
        tab_to(action)
        key("Enter")
        assert page.get_by_role("button", name="Go back").evaluate("e=>e===document.activeElement")
        assert route in page.locator("#explain").inner_text()
        fits("#confirm")
        if page.locator("#explain").evaluate("e=>e.scrollHeight>e.clientHeight"):
            key("Shift+Tab")
            assert active() == "explain"
            key("End")
            assert page.locator("#explain").evaluate("""async p => {
                for (let frame = 0; frame < 90; frame++) {
                    if (p.scrollTop + p.clientHeight >= p.scrollHeight - 1) return true;
                    await new Promise(requestAnimationFrame);
                }
                return false;
            }"""), "End did not reach the full recovery route"
        key("Escape")
        assert active() == action
    tab_to("olderJobs")
    key("Enter")
    request = page.evaluate("messages.at(-1)")
    assert request["before"] == "20-1.job"
    receive(dict(jobs=[dict(id="15-1.job", job=job, files=1, completed=1, recheck=True)],
                 request=request["request"]))
    assert active() == "jobAction1"
    assert page.locator("#olderJobs").is_hidden()
    assert page.locator("#jobAction1").inner_text() == "Recheck"
    key("Escape")
    assert active() == "recovery"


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
