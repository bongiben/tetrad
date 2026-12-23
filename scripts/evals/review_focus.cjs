/* Review Focus regression assertions (Playwright, temp DB server).
 * Run with scripts/evals/review-focus.sh.
 */
let chromium;
try {
  ({ chromium } = require('playwright'));
} catch (_) {
  const mod = process.env.PLAYWRIGHT_MODULE;
  if (!mod) {
    console.error('Playwright not found. Run `npm install playwright` or set PLAYWRIGHT_MODULE.');
    process.exit(1);
  }
  ({ chromium } = require(mod));
}
const BASE_URL = process.env.BASE_URL || 'http://127.0.0.1:4024';

async function api(method, route, body) {
  const headers = { 'X-Requested-With': 'tetrad' };
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  const res = await fetch(BASE_URL + route, {
    method,
    headers,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  if (!res.ok) throw new Error(`${method} ${route} -> ${res.status} ${await res.text()}`);
  if (res.status === 204) return null;
  return res.json();
}

function localDate() {
  const d = new Date();
  const p = (n) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

async function main() {
  const today = localDate();
  const results = [];
  const run = async (name, fn) => {
    try {
      await fn();
      results.push({ name, ok: true });
      console.log(`OK   ${name}`);
    } catch (err) {
      results.push({ name, ok: false, err: String(err && err.message ? err.message : err) });
      console.log(`FAIL ${name}: ${err && err.message ? err.message : err}`);
    }
    try {
      await page.evaluate(() => document.querySelectorAll('dialog[open]').forEach((d) => d.close()));
    } catch (_) {}
  };

  // Seed: tagged pair, timer tasks, completion task
  const tag = await api('POST', '/api/tags', { name: 'alpha' });
  const a = await api('POST', '/api/tasks', {
    title: 'Alpha task',
    due_date: today,
    is_urgent: false,
    is_important: true,
  });
  await api('POST', '/api/tasks/bulk_tags', {
    task_ids: [a.id],
    tag_id: tag.id,
    action: 'add',
  });
  const b = await api('POST', '/api/tasks', {
    title: 'Beta task',
    due_date: today,
    is_urgent: false,
    is_important: true,
  });
  const timerTask = await api('POST', '/api/tasks', {
    title: 'Timer editor task',
    is_urgent: true,
    is_important: true,
  });
  const deleteTask = await api('POST', '/api/tasks', {
    title: 'Timer delete task',
    is_urgent: true,
    is_important: true,
  });
  const doneTask = await api('POST', '/api/tasks', {
    title: 'Work done advance task',
    is_urgent: true,
    is_important: true,
  });

  const browser = await chromium.launch({ headless: true });
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
  const page = await context.newPage();
  page.setDefaultTimeout(4000);
  const consoleErrors = [];
  page.on('console', (m) => {
    if (m.type() === 'error') consoleErrors.push(m.text());
  });
  page.on('pageerror', (e) => consoleErrors.push(String(e)));

  await page.goto(`${BASE_URL}/#matrix`, { waitUntil: 'networkidle' });
  await page.waitForSelector('#matrix:not(.hidden) .card');

  await run('filters are contextual and preserve Matrix filter', async () => {
    await page.selectOption('#tag-filter', tag.id);
    await page.waitForFunction(() => document.querySelectorAll('#matrix .card').length === 1);
    await page.click('#view-today');
    await page.waitForSelector('#today:not(.hidden)');
    const todayText = await page.textContent('#today');
    if (!todayText.includes('Alpha task') || !todayText.includes('Beta task'))
      throw new Error('Today should ignore Matrix tag filter');
    await page.click('#view-work');
    await page.waitForSelector('#work:not(.hidden)');
    await page.selectOption('#work-queue', 'all');
    await page.waitForFunction(() => document.getElementById('work-progress').textContent.includes('of'));
    const workText = await page.textContent('#work');
    if (!workText.includes('Alpha task') || !workText.includes('Beta task'))
      throw new Error('Work should ignore Matrix tag filter');
    await page.click('#view-calendar');
    await page.waitForSelector('#calendar:not(.hidden)');
    await page.waitForTimeout(150);
    const calText = await page.textContent('#calendar');
    if (!calText.includes('Alpha task') || !calText.includes('Beta task'))
      throw new Error('Calendar should ignore Matrix tag filter');
    await page.click('#view-matrix');
    await page.waitForSelector('#matrix:not(.hidden)');
    if ((await page.inputValue('#tag-filter')) !== tag.id)
      throw new Error('Matrix tag filter not preserved');
    if ((await page.locator('#matrix .card').count()) !== 1)
      throw new Error('Matrix filtered result not preserved');
    await page.selectOption('#tag-filter', '');
  });

  await run('Focus in Work from Matrix resets to one-task queue', async () => {
    await page.click('#view-list');
    await page.waitForSelector('#list:not(.hidden) .row');
    const rows = page.locator('#list-rows .row');
    const n = await rows.count();
    for (let i = 0; i < n; i++) {
      const title = await rows.nth(i).locator('.row-title').textContent();
      if (title.includes('Alpha task') || title.includes('Beta task')) {
        await rows.nth(i).locator('input[type="checkbox"]').first().check();
      }
    }
    await page.click('#bulk-work');
    await page.waitForSelector('#work:not(.hidden) .work-card');
    const prog1 = await page.textContent('#work-progress');
    if (!/of 2/.test(prog1)) throw new Error(`expected 2-task picked queue, got: ${prog1}`);
    await page.click('#view-matrix');
    await page.waitForSelector('#matrix-next:not(.hidden) .matrix-next-work');
    await page.click('.matrix-next-work');
    await page.waitForSelector('#work:not(.hidden) .work-card');
    const prog2 = await page.textContent('#work-progress');
    if (!/of 1/.test(prog2)) throw new Error(`Focus in Work inherited old queue: ${prog2}`);
  });

  await run('Weekly notes is the last section of Review', async () => {
    await page.click('#view-review');
    await page.waitForSelector('#review:not(.hidden)');
    const lastId = await page.evaluate(() => {
      const r = document.getElementById('review');
      return r.lastElementChild ? r.lastElementChild.id : '';
    });
    if (lastId !== 'weekly-notes') throw new Error(`last child is ${lastId || '(none)'}`);
  });

  await run('Settings actions surface feedback inside the dialog', async () => {
    await page.click('#settings-btn');
    await page.waitForSelector('#settings-dialog[open]');
    await page.click('#import-btn');
    await page.waitForSelector('#import-dialog[open]');
    await page.fill('#import-paste', 'Settings feedback task');
    await page.click('#import-submit');
    await page.waitForSelector('#import-dialog', { state: 'hidden' });
    await page.waitForFunction(
      () => {
        const el = document.getElementById('settings-status');
        return !!el && /Imported/.test(el.textContent);
      },
      null,
      { timeout: 5000 }
    );
  });

  await run('Settings suppresses n and restores focus on Esc; / searches', async () => {
    await page.click('#settings-btn');
    await page.waitForSelector('#settings-dialog[open]');
    await page.keyboard.press('n');
    if (await page.$('#editor[open]')) throw new Error('n opened editor behind Settings');
    await page.keyboard.press('Escape');
    await page.waitForSelector('#settings-dialog', { state: 'hidden' });
    const active = await page.evaluate(() => document.activeElement && document.activeElement.id);
    if (active !== 'settings-btn') throw new Error(`focus returned to ${active}`);
    await page.keyboard.press('/');
    if ((await page.evaluate(() => document.activeElement.id)) !== 'search')
      throw new Error('/ did not focus search');
  });

  await run('Completing via the editor stops the active timer and sums time', async () => {
    await api('POST', '/api/timer/start', { task_id: timerTask.id });
    await page.click('#view-work');
    await page.waitForSelector('#work:not(.hidden)');
    await page.waitForSelector('#work-time-totals');
    // Make the timer task the current Work task via Matrix editor
    await page.click('#view-matrix');
    await page.waitForSelector('#matrix:not(.hidden)');
    await page.locator('#matrix .card', { hasText: 'Timer editor task' }).locator('.card-title').click();
    await page.waitForSelector('#editor[open]');
    await page.click('#edit-work-btn');
    await page.waitForSelector('#work:not(.hidden) .work-card');
    await page.click('.work-actions button:has-text("Edit")');
    await page.waitForSelector('#editor[open]');
    await page.check('#edit-completed');
    await page.click('#edit-save');
    await page.waitForSelector('#complete-dialog[open]');
    let tasksNow = await api('GET', '/api/tasks');
    if (tasksNow.find((t) => t.id === timerTask.id).completed)
      throw new Error('task completed before confirmation');
    if (!(await api('GET', '/api/timer')))
      throw new Error('timer stopped before completion was confirmed');
    // Cancel leaves the task open and the timer running
    await page.click('#complete-cancel');
    await page.waitForSelector('#complete-dialog', { state: 'hidden' });
    tasksNow = await api('GET', '/api/tasks');
    if (tasksNow.find((t) => t.id === timerTask.id).completed)
      throw new Error('Cancel completed the task');
    if (!(await api('GET', '/api/timer')))
      throw new Error('Cancel stopped the timer');
    // Reopen editor, request completion again, then confirm
    await page.click('.work-actions button:has-text("Edit")');
    await page.waitForSelector('#editor[open]');
    await page.check('#edit-completed');
    await page.click('#edit-save');
    await page.waitForSelector('#complete-dialog[open]');
    await page.click('#complete-save');
    await page.waitForSelector('#complete-dialog', { state: 'hidden' });
    const active = await api('GET', '/api/timer');
    if (active) throw new Error('timer still running after confirmed completion');
    tasksNow = await api('GET', '/api/tasks');
    if (!tasksNow.find((t) => t.id === timerTask.id).completed)
      throw new Error('confirmed completion did not complete the task');
  });

  await run('Deleting a task stops its active timer', async () => {
    await api('POST', '/api/timer/start', { task_id: deleteTask.id });
    await page.click('#view-matrix');
    await page.waitForSelector('#matrix:not(.hidden)');
    await page.locator('#matrix .card', { hasText: 'Timer delete task' }).locator('.card-title').click();
    await page.waitForSelector('#editor[open]');
    page.once('dialog', (d) => d.accept());
    await page.click('#edit-delete');
    await page.waitForSelector('#editor', { state: 'hidden' });
    await page.waitForFunction(async () => true);
    const active = await api('GET', '/api/timer');
    if (active) throw new Error('timer still running after task delete');
  });

  await run('Work Done auto-advances and empty state returns to Matrix', async () => {
    await api('POST', '/api/tasks', { title: 'ZZAdvance A', is_urgent: false, is_important: false });
    await api('POST', '/api/tasks', { title: 'ZZAdvance B', is_urgent: false, is_important: false });
    await page.reload({ waitUntil: 'networkidle' });
    await page.waitForSelector('#matrix:not(.hidden)');
    await page.fill('#search', 'ZZAdvance');
    await page.click('#view-work');
    await page.waitForSelector('#work:not(.hidden)');
    await page.selectOption('#work-queue', 'all');
    await page.waitForSelector('.work-card');
    const before = await page.textContent('#work-progress');
    if (!/of 2/.test(before)) throw new Error(`expected 2 active tasks, got: ${before}`);
    await page.click('.work-actions button.primary');
    await page.waitForSelector('#complete-dialog[open]');
    await page.click('#complete-save');
    await page.waitForSelector('#complete-dialog', { state: 'hidden' });
    await page.waitForSelector('.work-card');
    const after = await page.textContent('#work-progress');
    if (!/of 1/.test(after)) throw new Error(`queue did not advance to 1 task: ${after}`);
    await page.click('.work-actions button.primary');
    await page.waitForSelector('#complete-dialog[open]');
    await page.click('#complete-save');
    await page.waitForSelector('#complete-dialog', { state: 'hidden' });
    await page.waitForSelector('.work-empty-actions');
    const backs = await page.$$eval('.work-empty-actions button', (els) => els.map((e) => e.textContent));
    if (!backs.includes('Back to Matrix')) throw new Error(`missing Back to Matrix: ${backs.join(', ')}`);
    await page.click('.work-empty-actions button:has-text("Back to Matrix")');
    await page.waitForSelector('#matrix:not(.hidden)');
  });

  await run('Mobile Settings keeps all controls reachable', async () => {
    const mctx = await browser.newContext({ viewport: { width: 390, height: 844 } });
    const mp = await mctx.newPage();
    mp.setDefaultTimeout(4000);
    await mp.goto(`${BASE_URL}/#matrix`, { waitUntil: 'networkidle' });
    await mp.waitForSelector('#matrix:not(.hidden)');
    await mp.click('#settings-btn');
    await mp.waitForSelector('#settings-dialog[open]');
    for (const sel of [
      '#tags-btn', '#import-btn', '#sync-joplin-btn', '#auto-move-days',
      '#backup-btn', '#help-btn', '#logout-btn',
    ]) {
      const box = await mp.locator(sel).boundingBox();
      if (!box) throw new Error(`${sel} not reachable in mobile Settings`);
    }
    const overflow = await mp.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
    if (overflow) throw new Error('horizontal overflow at 390px');
    await mctx.close();
  });

  await browser.close();
  if (consoleErrors.length) {
    console.log(`FAIL console errors: ${consoleErrors.slice(0, 3).join(' | ')}`);
    results.push({ name: 'console errors', ok: false });
  }
  const failed = results.filter((r) => !r.ok).length;
  console.log(`review-focus: ${results.length - failed}/${results.length} passed`);
  if (failed) process.exit(1);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
