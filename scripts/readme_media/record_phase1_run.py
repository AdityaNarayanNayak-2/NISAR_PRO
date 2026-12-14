"""Record the real dashboard flow with a CDP screencast: New run -> pick two S-band scenes -> Run -> result.
Needs playwright (pip) and Chrome; run demo_gateway.sh first (isolated gateway on :3100, empty results, own scene folder).
Writes frames + log.json to OUT below; then build_phase1_preview.py.
import asyncio, time, json
from playwright.async_api import async_playwright
OUT = "/tmp/gif_work/p1/frames"
CURSOR = """
(() => { if (document.getElementById('fakecur')) return;
 const c=document.createElement('div'); c.id='fakecur';
 c.innerHTML='<svg width="28" height="28" viewBox="0 0 24 24"><path d="M3 2l7.5 19 2.6-7.9L21 10.5z" fill="#fff" stroke="#111" stroke-width="1.4" stroke-linejoin="round"/></svg>';
 Object.assign(c.style,{position:'fixed',left:'800px',top:'500px',zIndex:2147483647,pointerEvents:'none',transition:'left .55s cubic-bezier(.3,.7,.2,1), top .55s cubic-bezier(.3,.7,.2,1)',filter:'drop-shadow(0 2px 4px rgba(0,0,0,.5))'});
 const r=document.createElement('div'); r.id='fakering';
 Object.assign(r.style,{position:'fixed',width:'40px',height:'40px',borderRadius:'50%',border:'3px solid rgba(255,255,255,.9)',zIndex:2147483646,pointerEvents:'none',opacity:0,transform:'translate(-50%,-50%) scale(.4)',transition:'opacity .35s, transform .35s'});
 document.body.append(c,r); })()
"""
async def main():
    async with async_playwright() as p:
        b = await p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--use-gl=angle","--use-angle=swiftshader","--enable-unsafe-swiftshader"])
        ctx = await b.new_context(viewport={"width":1600,"height":900})
        pg = await ctx.new_page()
        n = 0; log = []
        async def shot(tag=""):
            nonlocal n
            log.append([n, round(time.time()-t0,2), tag]); n += 1
        async def hold(sec, tag="", step=0.25):
            end = time.time()+sec
            while time.time() < end:
                await shot(tag); await asyncio.sleep(step)
        async def move(loc, tag):
            bb = await loc.bounding_box()
            x, y = bb["x"]+bb["width"]*0.5, bb["y"]+bb["height"]*0.55
            await pg.evaluate(f"(()=>{{const c=document.getElementById('fakecur');c.style.left='{x}px';c.style.top='{y}px'}})()")
            await hold(0.7, tag, 0.12)
            await pg.evaluate(f"(()=>{{const r=document.getElementById('fakering');r.style.left='{x}px';r.style.top='{y}px';r.style.opacity=1;r.style.transform='translate(-50%,-50%) scale(1)';setTimeout(()=>{{r.style.opacity=0;r.style.transform='translate(-50%,-50%) scale(.4)'}},350)}})()")
            await shot(tag)

        async def mask():
            await pg.evaluate("""() => document.querySelectorAll('input').forEach(i => { if (i.value && i.value.startsWith('/home/')) { i.value = i.value.replace(/^\\/home\\/[^\\/]+/, '~'); } })""")
        cdp = await ctx.new_cdp_session(pg)
        frames = []
        import base64
        def on_frame(ev):
            frames.append((ev["metadata"]["timestamp"], ev["data"]))
            asyncio.ensure_future(cdp.send("Page.screencastFrameAck", {"sessionId": ev["sessionId"]}))
        cdp.on("Page.screencastFrame", on_frame)
        t0 = time.time()
        await pg.goto("http://127.0.0.1:3100/app", wait_until="networkidle"); await pg.wait_for_timeout(2500)
        await pg.evaluate(CURSOR)
        await cdp.send("Page.startScreencast", {"format": "jpeg", "quality": 92, "maxWidth": 1600, "maxHeight": 900, "everyNthFrame": 1})
        await hold(1.2, "home")
        nb = pg.get_by_role("button", name="New run").last
        await move(nb, "click_new"); await nb.click(); await hold(1.2, "panel")
        sels = pg.locator("select").filter(has_text="Choose a scene")
        s1, s2 = sels.nth(0), sels.nth(1)
        opts = await s1.locator("option").all_inner_texts(); print(opts)
        base = [o for o in opts if o.startswith("S") and "31 Aug" in o][0]
        act = [o for o in opts if o.startswith("S") and "12 Sep" in o][0]
        await move(s1, "pick1"); await s1.select_option(label=base); await mask(); await hold(1.2, "picked1")
        await move(s2, "pick2"); await s2.select_option(label=act); await mask(); await hold(1.4, "picked2")
        run = pg.get_by_role("button", name="Run", exact=True)
        await move(run, "click_run"); await run.click()
        t_run = time.time()
        done = False
        while time.time() - t_run < 120:
            await shot("running")
            await asyncio.sleep(0.2)
            st = await pg.evaluate("() => fetch('/jobs').then(r=>r.json()).then(j=>JSON.stringify(j).slice(0,4000))")
            if '"completed"' in st.lower() or 'succeeded' in st.lower() or '"done"' in st.lower():
                done = True; break
        print("run seconds", round(time.time()-t_run,1), "done", done)
        await hold(3, "result", 0.3)
        fit = pg.get_by_role("button", name="Fit to run")
        await move(fit, "fit"); await fit.click()
        await hold(7, "zoomed", 0.3)
        await pg.mouse.move(700, 450); await pg.mouse.wheel(0, -1)
        await hold(2, "end", 0.3)
        await cdp.send("Page.stopScreencast")
        ts = []
        for i, (t, d) in enumerate(frames):
            open(f"{OUT}/{i:05d}.jpg", "wb").write(base64.b64decode(d)); ts.append(t)
        json.dump({"marks": [[tag, round(t0 + tt, 3)] for _, tt, tag in log], "ts": ts}, open(f"{OUT}/log.json","w"))
        print("frames", len(frames))
        await ctx.close(); await b.close()
asyncio.run(main())
