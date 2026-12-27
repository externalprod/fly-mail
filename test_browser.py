"""Headless Chromium end-to-end test against an isolated FlyMail process."""
import os
from playwright.sync_api import expect, sync_playwright
from test_support import Mailbox, setup

exe, tmp, root = setup()
mail = root / "mail"
mail.mkdir()
raw = (b"From: Support <help@example.test>\r\n"
       b"Reply-To: me+one@example.test, me+two@example.test\r\n"
       b"Subject: Ticket\r\nMessage-ID: <ticket@example.test>\r\n\r\nBody\r\n")
(mail / "ticket.eml").write_bytes(raw)
try:
    with Mailbox(exe, root, "IMPORT_MAIL=yes") as box, sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("FLY_MAIL_CHROMIUM"))
        page = browser.new_page()
        page.set_default_timeout(8000)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(box.url)
        page.fill("#password", box.password)
        page.click("#auth button")
        expect(page.locator(".mail time")).not_to_have_text("Invalid Date")
        page.locator(".mail").click()
        expect(page.locator(".body")).to_have_text("Body")
        expect(page.locator(".mail.unread")).to_have_count(0)
        with page.expect_download() as download:
            page.get_by_role("button", name="Download original .eml").click()
        assert download.value.path().read_bytes() == raw
        page.get_by_role("button", name="Reply", exact=True).click()
        expect(page.locator("#to")).to_have_value("me+one@example.test")
        page.select_option("#recipients", "me+two@example.test")
        expect(page.locator("#to")).to_have_value("me+two@example.test")
        page.fill("#body", "Answer")
        page.click("#send .primary")
        expect(page.locator("#items .mail")).to_have_count(2)
        assert b"In-Reply-To: <ticket@example.test>" in next(
            f for f in mail.glob("*.eml") if f.name != "ticket.eml").read_bytes()
        page.click("#write")
        expect(page.locator("#choices")).to_be_hidden()
        expect(page.locator("#to")).to_have_value("")
        page.click("#cancel")
        page.set_viewport_size({"width": 390, "height": 810})
        page.click("#back")
        page.locator("#items .mail").first.click()
        expect(page.locator(".body")).to_contain_text("Answer")
        page.click("#back")
        page.click("#menu")
        page.click("#logout")
        expect(page.locator("#login")).to_be_visible()
        assert not errors, errors
        browser.close()
        print("Chromium desktop and mobile webmail checks passed")
finally:
    tmp.cleanup()
