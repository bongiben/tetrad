const state = {
  tasks: [],
  tags: [],
  view: 'matrix',
  viewScroll: {},
  workReturnView: 'matrix',
  openSteps: new Set(),
  search: '',
  tagFilter: '',
  status: 'active',
  showCompleted: false,
  sortBy: 'due',
  selected: new Set(),
  editingId: null,
  editingOriginalTags: new Set(),
  editingSubtasks: [],
  editingOriginalSubtasks: new Map(),
  importTab: 'paste',
  importItems: [],
  importErrors: [],
  stats: null,
  mobileQuadrant: '1,1',
  workQueue: 'all',
  workIndex: 0,
  workLastDone: null,
  workPicked: [],
  activeTimer: null,
  timeTotals: null,
  timeEntries: [],
  inAutoMove: false,
  undoStack: [],
  weekly: { week_start: '', state: {} },
  justMovedId: null,
  auditLimit: 5,
  backups: null,
  editingCompleted: false,
  lastSavedTaskId: null,
  workOutcome: null,
  workOutcomeTaskId: null,
  statusPrompt: null,
  statusPromptTask: null,
  inlineEditId: null,
  lastTrackedView: null,
  calendarMonth: new Date(new Date().getFullYear(), new Date().getMonth(), 1),
  calendarSelected: localDateStr(),
};

const QUADRANTS = [
  { label: 'Do Now', urgent: true, important: true, value: '1,1' },
  { label: 'Schedule', urgent: false, important: true, value: '0,1' },
  { label: 'Batch', urgent: true, important: false, value: '1,0' },
  { label: 'Drop', urgent: false, important: false, value: '0,0' },
];

const QUADRANT_BY_TOKEN = {
  'do-now': [true, true],
  schedule: [false, true],
  batch: [true, false],
  drop: [false, false],
};

const CATEGORY_TAGS = [
  'admin-finance',
  'health',
  'home',
  'kids',
  'job-study',
  'projects',
  'garden-hobbies',
];
const IMPORTANT_CATEGORIES = [
  'admin-finance',
  'health',
  'home',
  'kids',
  'job-study',
  'projects',
];
const OUTCOME_OPTIONS = [
  ['done', 'Done'],
  ['blocked', 'Blocked'],
  ['too_big', 'Too big'],
  ['unclear', 'Unclear'],
  ['waiting', 'Waiting'],
  ['not_important', 'Not important'],
];
const STATUS_LABELS = {
  too_big: 'Too big',
  paused: 'Paused',
  dropped: 'Dropped',
};
const BUSY_STATUSES = ['too_big', 'paused'];

function statusLabel(s) {
  return STATUS_LABELS[s] || s;
}

function isOpenTask(t) {
  return !t.completed && t.work_status !== 'dropped';
}

function sortByPriority(tasks) {
  return [...tasks].sort(
    (a, b) => (a.position - b.position) || compareText(a.title, b.title)
  );
}

const WEEKLY_STEPS = [
  ['process_inbox', 'Process Inbox (triage or delete captures)'],
  ['fix_uncategorised', 'Give uncategorised tasks a category'],
  ['review_due_audit', 'Review due/overdue and quadrant audit'],
  ['pick_outcomes', "Pick next week's 3 outcomes"],
  ['check_metrics', 'Check added vs completed and time'],
  ['rebalance_quadrants', 'Rebalance quadrants / drop what no longer matters'],
];

function isUncategorised(t) {
  return !(t.tags || []).some((g) => CATEGORY_TAGS.includes(g.name));
}

function categoryNameFor(t) {
  const g = (t.tags || []).find((x) => CATEGORY_TAGS.includes(x.name));
  return g ? g.name : '';
}

function weekStartStr(d = new Date()) {
  const day = d.getDay();
  const offset = day === 0 ? 6 : day - 1;
  const monday = new Date(d.getFullYear(), d.getMonth(), d.getDate() - offset);
  return localDateStr(monday);
}

function track(event) {
  api('POST', '/api/usage', { event }).catch(() => {});
}

function classifySuggestion(category, dueDate) {
  const today = localDateStr();
  let urgent = false;
  let urgentWhy = 'no due date in the window';
  if (dueDate) {
    if (dueDate <= today) {
      urgent = true;
      urgentWhy = dueDate < today ? `overdue since ${dueDate}` : `due today (${dueDate})`;
    } else {
      urgentWhy = `due ${dueDate} (outside today/overdue window)`;
    }
  }
  const important = category ? IMPORTANT_CATEGORIES.includes(category) : false;
  const importantWhy = category
    ? `${category} is ${important ? 'important' : 'not important'}`
    : 'no category (treated as not important)';
  return {
    urgent,
    important,
    reason: `Urgent: ${urgentWhy}. Important: ${importantWhy}.`,
  };
}

function auditSuggestions() {
  return state.tasks
    .filter((t) => isOpenTask(t) && !t.is_inbox)
    .map((t) => {
      const sug = classifySuggestion(categoryNameFor(t), t.due_date);
      if (sug.urgent === t.is_urgent && sug.important === t.is_important) return null;
      const q = QUADRANTS.find(
        (x) => x.urgent === sug.urgent && x.important === sug.important
      );
      return { t, sug, q };
    })
    .filter(Boolean);
}

function updateAuditReminder() {
  const n = auditSuggestions().length;
  const rv = $('view-review');
  if (rv) rv.textContent = n ? `Review (${n})` : 'Review';
  const mrv = document.querySelector('#mobile-nav button[data-view="review"]');
  if (mrv) mrv.textContent = n ? `Review (${n})` : 'Review';
  const link = $('today-audit-link');
  if (link) {
    link.classList.toggle('hidden', !n);
    link.textContent = n
      ? `Quadrant audit: ${n} suggestion(s) — open Review`
      : '';
  }
}

const $ = (id) => document.getElementById(id);

async function api(method, path, body) {
  const headers = { 'X-Requested-With': 'tetrad' };
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  const res = await fetch(path, {
    method,
    headers,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  if (!res.ok) {
    let msg = res.statusText;
    try {
      const j = await res.json();
      if (j.error) msg = j.error;
    } catch (_) {}
    throw new Error(msg);
  }
  if (res.status === 204) return null;
  return res.json();
}

let toastTimer = null;
function toast(msg) {
  const el = $('toast');
  el.textContent = msg;
  el.classList.add('show');
  const ss = $('settings-status');
  if (ss && $('settings-dialog') && $('settings-dialog').open) ss.textContent = msg;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove('show'), 2800);
}

function fail(e) {
  toast(e.message || String(e));
}

function localDateStr(d = new Date()) {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

function compareText(a, b) {
  return a.localeCompare(b, undefined, { sensitivity: 'base' });
}

function compareDue(a, b) {
  if (a.due_date && b.due_date) {
    if (a.due_date !== b.due_date) return a.due_date < b.due_date ? -1 : 1;
  } else if (a.due_date) {
    return -1;
  } else if (b.due_date) {
    return 1;
  }
  return compareText(a.title, b.title);
}

function sortTasks(tasks) {
  const arr = [...tasks];
  if (state.sortBy === 'title') arr.sort((a, b) => compareText(a.title, b.title));
  else if (state.sortBy === 'manual')
    arr.sort((a, b) => (a.position - b.position) || compareText(a.title, b.title));
  else arr.sort(compareDue);
  return arr;
}

function matchesFilters(t, { contextual = true } = {}) {
  if (contextual) {
    if (state.tagFilter === '__uncategorised__') {
      if (!isUncategorised(t)) return false;
    } else if (state.tagFilter && !t.tags.some((g) => g.id === state.tagFilter)) return false;
  }
  const q = state.search.trim().toLowerCase();
  if (q) {
    const hay = `${t.title}\n${t.notes || ''}`.toLowerCase();
    if (!hay.includes(q)) return false;
  }
  return true;
}

function matchesListStatus(t) {
  if (state.status === 'active') return !t.completed && t.work_status !== 'dropped';
  if (state.status === 'completed') return t.completed;
  if (state.status === 'paused') return !t.completed && t.work_status === 'paused';
  if (state.status === 'too_big') return !t.completed && t.work_status === 'too_big';
  if (state.status === 'dropped') return !t.completed && t.work_status === 'dropped';
  return true;
}

function quadrantValue(t) {
  return `${t.is_urgent ? 1 : 0},${t.is_important ? 1 : 0}`;
}

function quadrantLabel(t) {
  if (t.is_urgent && t.is_important) return 'Do Now';
  if (t.is_important) return 'Schedule';
  if (t.is_urgent) return 'Batch';
  return 'Drop';
}

function daysDiff(dueStr) {
  const today = new Date(`${localDateStr()}T00:00:00`);
  const due = new Date(`${dueStr}T00:00:00`);
  return Math.round((due - today) / 86400000);
}

function dueLabel(t, now = new Date()) {
  if (!t.due_date) return null;
  const diffDays = daysDiff(t.due_date);
  if (t.due_time) {
    const target = new Date(`${t.due_date}T${t.due_time}:00`);
    const diffMs = target - now;
    if (!t.completed && diffMs < 0) {
      const mins = Math.abs(Math.floor(diffMs / 60000));
      if (mins < 60) return { text: `Overdue ${Math.max(1, mins)}m`, cls: 'overdue' };
      const hrs = Math.floor(mins / 60);
      if (hrs < 24) return { text: `Overdue ${hrs}h ${mins % 60}m`, cls: 'overdue' };
      const days = Math.floor(hrs / 24);
      return { text: `Overdue ${days}d ${hrs % 24}h`, cls: 'overdue' };
    }
    if (diffMs >= 0) {
      const mins = Math.floor(diffMs / 60000);
      if (mins < 60) return { text: `in ${Math.max(1, mins)}m`, cls: diffDays === 0 ? 'today' : '' };
      const hrs = Math.floor(mins / 60);
      if (hrs < 24) return { text: `in ${hrs}h ${mins % 60}m`, cls: diffDays === 0 ? 'today' : '' };
      const days = Math.floor(hrs / 24);
      const extra = hrs % 24;
      return { text: `in ${days}d${extra ? ` ${extra}h` : ''}`, cls: '' };
    }
  }
  if (!t.completed && diffDays < 0) {
    const days = Math.abs(diffDays);
    return { text: days === 1 ? 'Overdue 1d' : `Overdue ${days}d`, cls: 'overdue' };
  }
  if (diffDays === 0) return { text: 'Today', cls: 'today' };
  if (diffDays === 1) return { text: 'Tomorrow', cls: '' };
  if (diffDays > 1 && diffDays <= 14) return { text: `in ${diffDays}d`, cls: '' };
  return { text: t.due_date, cls: '' };
}

function dueChip(t) {
  if (!t.due_date) return null;
  const span = document.createElement('span');
  const info = dueLabel(t, new Date());
  span.className = `due ${info.cls || ''}`.trim();
  span.textContent = info.text;
  span.dataset.dueDate = t.due_date;
  span.dataset.dueTime = t.due_time || '';
  span.dataset.completed = t.completed ? '1' : '0';
  span.title = t.due_time ? `${t.due_date} ${t.due_time}` : t.due_date;
  return span;
}

function updateDueCountdowns() {
  const now = new Date();
  for (const span of document.querySelectorAll('.due[data-due-date]')) {
    const taskLike = {
      due_date: span.dataset.dueDate,
      due_time: span.dataset.dueTime || null,
      completed: span.dataset.completed === '1',
    };
    const info = dueLabel(taskLike, now);
    if (info) {
      span.className = `due ${info.cls || ''}`.trim();
      span.textContent = info.text;
    }
  }
}

function formatDuration(sec) {
  const s = Math.max(0, Math.round(sec || 0));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m`;
}

function formatTotals(todaySec, taskSec) {
  return `Today ${formatDuration(todaySec)} · This task ${formatDuration(taskSec)}`;
}

async function loadTimeTotals(taskId) {
  if (!taskId) {
    state.timeTotals = null;
    return;
  }
  try {
    const t = await api('GET', `/api/time_totals?task_id=${encodeURIComponent(taskId)}`);
    state.timeTotals = {
      taskId,
      today_seconds: t.today_seconds || 0,
      task_seconds: t.task_seconds || 0,
      fetchedAt: Date.now(),
    };
  } catch (_) {}
}

function formatClock(sec) {
  const s = Math.max(0, Math.floor(sec || 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  const pad = (n) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${pad(m)}:${pad(r)}` : `${pad(m)}:${pad(r)}`;
}

function tagChips(t) {
  const wrap = document.createElement('div');
  wrap.className = 'tags';
  for (const g of t.tags) {
    const span = document.createElement('span');
    span.className = 'chip';
    span.textContent = g.name;
    wrap.appendChild(span);
  }
  return wrap;
}

function updateUndoButton() {
  const btn = $('undo-btn');
  if (!btn) return;
  const last = state.undoStack[state.undoStack.length - 1];
  btn.disabled = !last;
  btn.title = last ? `Undo: ${last.label}` : 'Nothing to undo';
}

function pushUndo(label, undoFn) {
  state.undoStack.push({ label, undoFn });
  if (state.undoStack.length > 20) state.undoStack.shift();
  updateUndoButton();
}

async function undoLast() {
  const item = state.undoStack.pop();
  if (!item) return;
  try {
    await item.undoFn();
    track('undo');
    await refresh();
    toast(`Undid: ${item.label}`);
  } catch (e) {
    state.undoStack.push(item);
    fail(e);
  }
  updateUndoButton();
}

async function stopTimerIfTracking(taskId) {
  if (state.activeTimer && state.activeTimer.task_id === taskId) {
    await api('POST', '/api/timer/stop').catch(() => {});
  }
}

let confirmResolver = null;

function askConfirm(message, { title = 'Confirm', confirmLabel = 'Confirm' } = {}) {
  return new Promise((resolve) => {
    confirmResolver = resolve;
    $('confirm-title').textContent = title;
    $('confirm-message').textContent = message;
    $('confirm-ok').textContent = confirmLabel;
    $('confirm-dialog').showModal();
  });
}

function resolveConfirm(result) {
  const r = confirmResolver;
  confirmResolver = null;
  if ($('confirm-dialog').open) $('confirm-dialog').close();
  if (r) r(result);
}

let completingTask = null;

function openCompleteDialog(t, opts = {}) {
  completingTask = { task: t, fromWork: !!opts.fromWork, extraTitle: opts.title || t.title };
  $('complete-task-title').textContent = opts.title || t.title;
  $('complete-note').value = opts.note ?? t.completion_note ?? '';
  $('complete-minutes').value = '';
  const totalsEl = $('complete-time-totals');
  if (totalsEl) {
    totalsEl.textContent = 'Loading logged time…';
    const taskId = t.id;
    api('GET', `/api/time_totals?task_id=${encodeURIComponent(taskId)}`)
      .then((tot) => {
        if (completingTask && completingTask.task.id === taskId && totalsEl) {
          totalsEl.textContent = `Logged today: ${formatDuration(tot.today_seconds)} · This task: ${formatDuration(tot.task_seconds)}`;
        }
      })
      .catch(() => {
        if (totalsEl) totalsEl.textContent = '';
      });
  }
  $('complete-dialog').showModal();
  $('complete-note').focus();
}

async function submitCompleteDialog() {
  if (!completingTask) return;
  const { task, fromWork } = completingTask;
  const note = $('complete-note').value.trim();
  const mins = Number($('complete-minutes').value);
  try {
    await stopTimerIfTracking(task.id);
    await api('PATCH', `/api/tasks/${task.id}`, {
      completed: true,
      completion_note: note || null,
      work_status: null,
      status_note: null,
    });
    if (Number.isFinite(mins) && mins > 0) {
      await api('POST', `/api/tasks/${task.id}/time`, {
        seconds: Math.round(mins * 60),
      });
    }
    pushUndo('complete task', () =>
      api('PATCH', `/api/tasks/${task.id}`, {
        completed: false,
        completion_note: task.completion_note || null,
        work_status: task.work_status || null,
        status_note: task.status_note || null,
      })
    );
    if (fromWork) {
      state.workLastDone = task.id;
      track('work_done');
    }
    completingTask = null;
    $('complete-dialog').close();
    await refresh();
    await maybeAutoMove();
    if (fromWork) {
      const cardEl = document.querySelector('.work-card');
      if (cardEl) {
        cardEl.classList.remove('work-advance');
        void cardEl.offsetWidth;
        cardEl.classList.add('work-advance');
      }
    }
  } catch (e) {
    fail(e);
  }
}

async function toggleComplete(t, done) {
  if (done && !t.completed) {
    openCompleteDialog(t);
    return;
  }
  try {
    await api('PATCH', `/api/tasks/${t.id}`, { completed: false });
    pushUndo('reopen task', () =>
      api('PATCH', `/api/tasks/${t.id}`, { completed: true })
    );
    await refresh();
  } catch (e) {
    fail(e);
  }
}

function moveSelect(t) {
  const sel = document.createElement('select');
  sel.className = 'move-select';
  sel.title = 'Move to another quadrant';
  sel.setAttribute('aria-label', `Move ${t.title} to quadrant`);
  for (const q of QUADRANTS) {
    const opt = document.createElement('option');
    opt.value = q.value;
    opt.textContent = q.label;
    sel.appendChild(opt);
  }
  sel.value = quadrantValue(t);
  sel.addEventListener('change', async () => {
    const [urgent, important] = sel.value.split(',').map((v) => v === '1');
    try {
      await api('PATCH', `/api/tasks/${t.id}`, {
        is_urgent: urgent,
        is_important: important,
      });
      pushUndo('move task', () =>
        api('PATCH', `/api/tasks/${t.id}`, {
          is_urgent: t.is_urgent,
          is_important: t.is_important,
        })
      );
      await refresh();
    } catch (e) {
      fail(e);
      await refresh();
    }
  });
  return sel;
}

let dragState = null;

async function moveTaskDrop(t, urgent, important, dropCardId, before) {
  const sameQuad = t.is_urgent === urgent && t.is_important === important;
  if (sameQuad && !dropCardId) return;
  const quadrantTasks = sortByPriority(
    state.tasks.filter(
      (x) =>
        !x.is_inbox &&
        x.work_status !== 'dropped' &&
        x.is_urgent === urgent &&
        x.is_important === important &&
        x.id !== t.id
    )
  );
  let insertAt = quadrantTasks.length;
  if (dropCardId) {
    const idx = quadrantTasks.findIndex((x) => x.id === dropCardId);
    if (idx >= 0) insertAt = idx + (before ? 0 : 1);
  }
  const oldPositions = new Map(state.tasks.map((x) => [x.id, x.position]));
  const newOrder = [...quadrantTasks];
  newOrder.splice(insertAt, 0, t);
  try {
    await api('PATCH', `/api/tasks/${t.id}`, {
      is_urgent: urgent,
      is_important: important,
      position: (insertAt + 1) * 10,
    });
    for (let i = 0; i < newOrder.length; i++) {
      const item = newOrder[i];
      if (item.id === t.id) continue;
      const pos = (i + 1) * 10;
      if (oldPositions.get(item.id) !== pos) {
        await api('PATCH', `/api/tasks/${item.id}`, { position: pos });
      }
    }
    pushUndo('move task', async () => {
      await api('PATCH', `/api/tasks/${t.id}`, {
        is_urgent: t.is_urgent,
        is_important: t.is_important,
        position: t.position,
      });
      for (const item of newOrder) {
        if (item.id === t.id) continue;
        if (oldPositions.get(item.id) !== undefined) {
          await api('PATCH', `/api/tasks/${item.id}`, {
            position: oldPositions.get(item.id),
          });
        }
      }
    });
    state.justMovedId = t.id;
    await refresh();
    setTimeout(() => {
      const el = document.querySelector(`.card[data-id="${t.id}"]`);
      if (el) el.classList.remove('just-moved');
      if (state.justMovedId === t.id) state.justMovedId = null;
    }, 1100);
  } catch (err) {
    fail(err);
    await refresh();
  }
}

function attachDrag(handle, t, card) {
  handle.addEventListener('pointerdown', (e) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    e.preventDefault();
    try {
      handle.setPointerCapture(e.pointerId);
    } catch (_) {}
    dragState = {
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      active: false,
      card,
      target: null,
      dropCard: null,
      dropBefore: false,
      hoverCard: null,
      hoverTimer: null,
      mergeTriggered: false,
    };
  });

  const clearHoverTimer = () => {
    if (!dragState) return;
    if (dragState.hoverTimer) {
      clearTimeout(dragState.hoverTimer);
      dragState.hoverTimer = null;
    }
    if (dragState.hoverCard) {
      dragState.hoverCard.classList.remove('subtask-hover');
      dragState.hoverCard = null;
    }
  };

  handle.addEventListener('pointermove', (e) => {
    if (!dragState || dragState.pointerId !== e.pointerId) return;
    if (dragState.mergeTriggered) return;
    const dx = e.clientX - dragState.startX;
    const dy = e.clientY - dragState.startY;
    if (!dragState.active && Math.hypot(dx, dy) < 4) return;
    if (!dragState.active) {
      dragState.active = true;
      dragState.card.classList.add('dragging');
    }
    const el = document.elementFromPoint(e.clientX, e.clientY);
    const cardEl = el ? el.closest('.card') : null;
    const q = cardEl && cardEl !== dragState.card
      ? cardEl.closest('.quadrant')
      : el
        ? el.closest('.quadrant')
        : null;
    if (q !== dragState.target) {
      if (dragState.target) dragState.target.classList.remove('drop-target');
      dragState.target = q;
      if (q) q.classList.add('drop-target');
    }
    let nextDropCard = null;
    let nextBefore = false;
    if (cardEl && cardEl !== dragState.card) {
      nextDropCard = cardEl;
      const rect = cardEl.getBoundingClientRect();
      nextBefore = e.clientY < rect.top + rect.height / 2;
    }
    if (nextDropCard !== dragState.dropCard) {
      if (dragState.dropCard) {
        dragState.dropCard.classList.remove('drop-before', 'drop-after');
      }
      dragState.dropCard = nextDropCard;
    }
    if (dragState.dropCard) {
      dragState.dropCard.classList.toggle('drop-before', nextBefore);
      dragState.dropCard.classList.toggle('drop-after', !nextBefore);
      dragState.dropBefore = nextBefore;
    }

    // Holding over another task for 0.5s turns it into a parent task:
    // the dragged task becomes a step and the parent becomes Too big.
    const targetTask = nextDropCard
      ? state.tasks.find((x) => x.id === nextDropCard.dataset.id)
      : null;
    const canMerge =
      !!targetTask &&
      !!nextDropCard &&
      targetTask.work_status === 'too_big' &&
      !targetTask.completed &&
      !t.completed &&
      t.work_status !== 'dropped';
    if (canMerge) {
      if (dragState.hoverCard !== nextDropCard) {
        clearHoverTimer();
        dragState.hoverCard = nextDropCard;
        nextDropCard.classList.add('subtask-hover');
        dragState.hoverTimer = setTimeout(async () => {
          if (!dragState || dragState.mergeTriggered) return;
          const parent = state.tasks.find((x) => x.id === nextDropCard.dataset.id);
          if (!parent) return;
          dragState.mergeTriggered = true;
          dragState.hoverTimer = null;
          nextDropCard.classList.remove('subtask-hover', 'drop-before', 'drop-after');
          dragState.card.classList.remove('dragging');
          if (dragState.target) dragState.target.classList.remove('drop-target');
          try {
            handle.releasePointerCapture(e.pointerId);
          } catch (_) {}
          const ok = await askConfirm(
            `Add "${t.title}" as a step of "${parent.title}"?`,
            { title: 'Add as step', confirmLabel: 'Add as step' }
          );
          if (ok) await moveExistingAsStep(parent, t);
        }, 500);
      }
    } else {
      clearHoverTimer();
    }
  });

  const finish = async (e, cancelled) => {
    if (!dragState || dragState.pointerId !== e.pointerId) return;
    const ds = dragState;
    if (ds.hoverTimer) clearTimeout(ds.hoverTimer);
    if (ds.hoverCard) ds.hoverCard.classList.remove('subtask-hover');
    dragState = null;
    ds.card.classList.remove('dragging');
    if (ds.target) ds.target.classList.remove('drop-target');
    if (ds.dropCard) ds.dropCard.classList.remove('drop-before', 'drop-after');
    if (ds.mergeTriggered) return;
    if (cancelled || !ds.active || !ds.target) return;
    const urgent = ds.target.dataset.urgent === '1';
    const important = ds.target.dataset.important === '1';
    const dropCardId = ds.dropCard ? ds.dropCard.dataset.id : null;
    await moveTaskDrop(t, urgent, important, dropCardId, ds.dropBefore);
  };

  handle.addEventListener('pointerup', (e) => finish(e, false));
  handle.addEventListener('pointercancel', (e) => finish(e, true));
}

function suggestSteps(task) {
  const stop = new Set([
    'the', 'and', 'for', 'with', 'from', 'that', 'this', 'into', 'your',
    'get', 'put', 'make', 'check', 'plan', 'start', 'finish', 'task',
    'tasks', 'list', 'new', 'todo',
  ]);
  const words = (s) =>
    String(s || '')
      .toLowerCase()
      .replace(/[^a-z0-9\s]/g, ' ')
      .split(/\s+/)
      .filter((w) => w.length > 2 && !stop.has(w));
  const parentWords = new Set(words(task.title));
  const cat = categoryNameFor(task);
  return state.tasks
    .filter(
      (t) =>
        t.id !== task.id &&
        !t.completed &&
        !t.is_inbox &&
        t.title &&
        t.title.trim().toLowerCase() !== task.title.trim().toLowerCase()
    )
    .map((t) => {
      let score = 0;
      for (const w of words(t.title)) {
        if (parentWords.has(w)) score += 2;
      }
      if (cat && categoryNameFor(t) === cat) score += 1;
      return { t, score };
    })
    .filter((x) => x.score >= 2)
    .sort((a, b) => b.score - a.score || compareText(a.t.title, b.t.title))
    .slice(0, 3)
    .map((x) => x.t);
}

function buildCardSteps(t) {
  if (!t.subtasks || !t.subtasks.length) return null;
  const details = document.createElement('details');
  details.className = 'card-steps';
  details.open = state.openSteps.has(t.id);
  details.addEventListener('toggle', () => {
    if (details.open) state.openSteps.add(t.id);
    else state.openSteps.delete(t.id);
  });
  const summary = document.createElement('summary');
  const total = t.subtasks ? t.subtasks.length : 0;
  const done = t.subtasks ? t.subtasks.filter((s) => s.done).length : 0;
  const next = t.subtasks ? t.subtasks.find((s) => !s.done) : null;
  const bar = document.createElement('span');
  bar.className = 'steps-bar';
  const fill = document.createElement('span');
  fill.className = 'steps-fill';
  fill.style.width = total ? `${Math.round((done / total) * 100)}%` : '0%';
  bar.appendChild(fill);
  const label = document.createElement('span');
  label.className = 'steps-label';
  label.textContent = total ? `Steps ${done}/${total}` : '+ Add step (optional)';
  summary.append(bar, label);
  if (next) {
    const nx = document.createElement('span');
    nx.className = 'steps-next';
    nx.textContent = `Next: ${next.title}`;
    summary.appendChild(nx);
  } else if (total && done === total) {
    const nx = document.createElement('span');
    nx.className = 'steps-next';
    nx.textContent = 'All steps done';
    summary.appendChild(nx);
  }
  details.appendChild(summary);

  const list = document.createElement('div');
  list.className = 'card-steps-list';
  for (const s of t.subtasks || []) {
    const rowWrap = document.createElement('div');
    rowWrap.className = 'step-row-wrap';
    const row = document.createElement('label');
    row.className = 'step-row' + (s.done ? ' done' : '');
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.checked = s.done;
    cb.title = 'Toggle step';
    cb.addEventListener('change', async () => {
      try {
        await api('PATCH', `/api/subtasks/${s.id}`, { done: cb.checked });
        pushUndo('toggle step', () =>
          api('PATCH', `/api/subtasks/${s.id}`, { done: s.done })
        );
        track('subtask_toggle');
        await refresh();
      } catch (e) {
        fail(e);
      }
    });
    const text = document.createElement('span');
    text.textContent = s.title;
    row.append(cb, text);
    const moveWrap = document.createElement('span');
    moveWrap.className = 'subtask-move step-move-btns';
    const up = document.createElement('button');
    up.type = 'button';
    up.textContent = '↑';
    up.title = 'Move step up';
    up.addEventListener('click', (e) => {
      e.preventDefault();
      moveSubtaskOrder(t, s, -1);
    });
    const down = document.createElement('button');
    down.type = 'button';
    down.textContent = '↓';
    down.title = 'Move step down';
    down.addEventListener('click', (e) => {
      e.preventDefault();
      moveSubtaskOrder(t, s, 1);
    });
    moveWrap.append(up, down);
    const pull = document.createElement('button');
    pull.type = 'button';
    pull.className = 'step-pull-btn';
    pull.textContent = 'Pull out';
    pull.title = 'Turn this step back into its own task';
    pull.addEventListener('click', (e) => {
      e.preventDefault();
      pullOutSubtask(t, s);
    });
    rowWrap.append(row, moveWrap, pull);
    list.appendChild(rowWrap);
  }
  const addRow = document.createElement('div');
  addRow.className = 'step-add-row';
  const input = document.createElement('input');
  input.placeholder = 'Add step…';
  input.title = 'Add a step to this task';
  const addBtn = document.createElement('button');
  addBtn.type = 'button';
  addBtn.textContent = 'Add';
  const addStep = async () => {
    const title = input.value.trim();
    if (!title) return;
    try {
      await api('POST', `/api/tasks/${t.id}/subtasks`, { title });
      input.value = '';
      state.openSteps.add(t.id);
      await refresh();
    } catch (e) {
      fail(e);
    }
  };
  addBtn.addEventListener('click', addStep);
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      addStep();
    }
  });
  addRow.append(input, addBtn);
  list.appendChild(addRow);
  details.appendChild(list);
  return details;
}

function matrixCard(t) {
  const card = document.createElement('div');
  card.className =
    'card' +
    (t.completed ? ' completed' : '') +
    (t.work_status === 'dropped' ? ' dropped' : '') +
    (state.justMovedId === t.id ? ' just-moved' : '');
  card.dataset.id = t.id;

  const top = document.createElement('div');
  top.className = 'card-top';

  const handle = document.createElement('button');
  handle.type = 'button';
  handle.className = 'drag-handle';
  handle.title = 'Drag to move to another quadrant';
  handle.setAttribute('aria-label', `Drag ${t.title} to another quadrant`);
  handle.textContent = '⠿';
  attachDrag(handle, t, card);

  const cb = document.createElement('input');
  cb.type = 'checkbox';
  cb.checked = t.completed;
  cb.title = 'Mark complete';
  cb.setAttribute('aria-label', `Complete ${t.title}`);
  cb.addEventListener('change', () => toggleComplete(t, cb.checked));

  const title = document.createElement('button');
  title.type = 'button';
  title.className = 'card-title';
  title.textContent = t.title;
  title.title = 'Click to edit';
  title.addEventListener('click', () => openEditor(t));

  top.append(handle, cb, title);
  card.appendChild(top);

  const stepsEl = buildCardSteps(t);
  if (stepsEl) card.appendChild(stepsEl);

  if (t.notes && t.notes.trim()) {
    const details = document.createElement('details');
    details.className = 'note-preview';
    const summary = document.createElement('summary');
    summary.textContent = 'Note';
    const text = document.createElement('div');
    text.className = 'note-text';
    text.textContent = t.notes;
    details.append(summary, text);
    card.appendChild(details);
  }

  const foot = document.createElement('div');
  foot.className = 'card-foot';
  if (t.work_status) {
    const st = document.createElement('span');
    st.className = 'chip status-chip';
    st.textContent = statusLabel(t.work_status);
    st.title = t.status_note || statusLabel(t.work_status);
    foot.appendChild(st);
  }
  const due = dueChip(t);
  if (due) foot.appendChild(due);
  card.appendChild(foot);
  return card;
}

async function reorderInQuadrant(t, dir) {
  const tasks = sortByPriority(
    state.tasks.filter(
      (x) =>
        !x.is_inbox &&
        x.work_status !== 'dropped' &&
        x.is_urgent === t.is_urgent &&
        x.is_important === t.is_important &&
        !x.completed
    )
  );
  const idx = tasks.findIndex((x) => x.id === t.id);
  const j = idx + dir;
  if (idx < 0 || j < 0 || j >= tasks.length) return;
  const other = tasks[j];
  try {
    let posT = other.position;
    let posO = t.position;
    if (posT === posO) {
      if (dir < 0) {
        posT = other.position - 1;
        posO = other.position;
      } else {
        posT = other.position + 1;
        posO = other.position;
      }
    }
    await api('PATCH', `/api/tasks/${t.id}`, { position: posT });
    await api('PATCH', `/api/tasks/${other.id}`, { position: posO });
    await refresh();
  } catch (e) {
    fail(e);
  }
}

function renderSummary() {
  const el = $('due-summary');
  el.textContent = '';
  const today = localDateStr();
  const active = state.tasks.filter(
    (t) => isOpenTask(t) && !t.is_inbox && matchesFilters(t)
  );
  const overdue = active.filter((t) => t.due_date && t.due_date < today).length;
  const dueToday = active.filter((t) => t.due_date === today).length;
  if (!overdue && !dueToday) {
    const pill = document.createElement('span');
    pill.className = 'pill';
    pill.textContent = 'Nothing overdue or due today';
    el.appendChild(pill);
    return;
  }
  if (overdue) {
    const pill = document.createElement('span');
    pill.className = 'pill overdue';
    pill.textContent = `${overdue} overdue`;
    el.appendChild(pill);
  }
  if (dueToday) {
    const pill = document.createElement('span');
    pill.className = 'pill today';
    pill.textContent = `${dueToday} due today`;
    el.appendChild(pill);
  }
}

function renderMatrix() {
  for (const tab of document.querySelectorAll('#mobile-q-tabs button')) {
    tab.classList.toggle('active', tab.dataset.quadrant === state.mobileQuadrant);
  }
  const showDropped = state.status === 'dropped' || state.status === 'all';
  for (const panel of document.querySelectorAll('.quadrant')) {
    const urgent = panel.dataset.urgent === '1';
    const important = panel.dataset.important === '1';
    const listEl = panel.querySelector('[data-list]');
    listEl.textContent = '';
    const visible = sortByPriority(
      state.tasks.filter(
        (t) =>
          !t.is_inbox &&
          (showDropped || t.work_status !== 'dropped') &&
          t.is_urgent === urgent &&
          t.is_important === important &&
          matchesFilters(t) &&
          matchesListStatus(t)
      )
    );
    panel.querySelector('[data-count]').textContent = String(visible.length);
    panel.classList.toggle(
      'mobile-active',
      `${urgent ? 1 : 0},${important ? 1 : 0}` === state.mobileQuadrant
    );
    if (!visible.length) {
      const empty = document.createElement('div');
      empty.className = 'empty-state';
      empty.textContent = 'No tasks — add one below or drag a task here.';
      listEl.appendChild(empty);
    }
    for (const t of visible) listEl.appendChild(matrixCard(t));
  }
  const strip = $('matrix-next');
  if (strip) {
    strip.textContent = '';
    const visibleTasks = sortByPriority(
      state.tasks.filter(
        (t) =>
          !t.is_inbox &&
          (showDropped || t.work_status !== 'dropped') &&
          matchesFilters(t) &&
          matchesListStatus(t)
      )
    );
    const today = localDateStr();
    const next =
      state.status === 'active'
        ? visibleTasks.find(
            (t) => t.is_urgent && t.is_important && t.due_date && t.due_date <= today
          ) ||
          visibleTasks.find((t) => t.is_urgent && t.is_important) ||
          visibleTasks[0]
        : null;
    if (!next) {
      strip.classList.add('hidden');
    } else {
      strip.classList.remove('hidden');
      const label = document.createElement('span');
      label.className = 'matrix-next-label';
      label.textContent = 'Next';
      const title = document.createElement('button');
      title.type = 'button';
      title.className = 'matrix-next-title';
      title.textContent = next.title;
      title.title = 'Open this task';
      title.addEventListener('click', () => openEditor(next));
      const workBtn = document.createElement('button');
      workBtn.type = 'button';
      workBtn.className = 'matrix-next-work';
      workBtn.textContent = 'Focus in Work';
      workBtn.title = 'Open this task in Work';
      workBtn.addEventListener('click', () =>
        focusInWork(next.id, { returnTo: 'matrix' })
      );
      strip.append(label, title, workBtn);
    }
  }
  renderSummary();
}

function ensureTagId(name) {
  const existing = state.tags.find((g) => g.name === name);
  if (existing) return Promise.resolve(existing.id);
  return api('POST', '/api/tags', { name }).then((t) => {
    state.tags.push(t);
    return t.id;
  });
}

async function saveInlineEditor(t, title, dueRaw, dueTimeRaw, quadrantVal, completed, category, statusVal, statusNote) {
  const cleanTitle = title.trim();
  if (!cleanTitle) {
    toast('Title is required');
    return;
  }
  const noteClean = (statusNote || '').trim();
  const newlyComplete = completed && !t.completed;
  const completedForSave = t.completed && completed;
  const statusValNorm = completedForSave
    ? ''
    : newlyComplete
      ? t.work_status || ''
      : statusVal === 'completed'
        ? ''
        : statusVal;
  const statusNoteForSave = completedForSave
    ? null
    : newlyComplete
      ? t.status_note || null
      : noteClean || null;
  if (!completedForSave && !newlyComplete && statusValNorm === 'paused' && !noteClean) {
    toast('Status note is required for Paused');
    return;
  }
  const [urgent, important] = quadrantVal.split(',').map((v) => v === '1');
  try {
    await api('PATCH', `/api/tasks/${t.id}`, {
      title: cleanTitle,
      due_date: dueRaw || null,
      due_time: dueTimeRaw || null,
      is_urgent: urgent,
      is_important: important,
      completed: completedForSave,
      work_status: statusValNorm || null,
      status_note: statusNoteForSave,
    });
    const oldCat = categoryNameFor(t);
    if (oldCat !== category) {
      if (oldCat) {
        const oldTag = state.tags.find((g) => g.name === oldCat);
        if (oldTag) {
          await api('POST', '/api/tasks/bulk_tags', {
            task_ids: [t.id],
            tag_id: oldTag.id,
            action: 'remove',
          });
        }
      }
      if (category) {
        const tagId = await ensureTagId(category);
        await api('POST', '/api/tasks/bulk_tags', {
          task_ids: [t.id],
          tag_id: tagId,
          action: 'add',
        });
      }
    }
    state.inlineEditId = null;
    await refresh();
    if (newlyComplete) {
      openCompleteDialog({
        ...t,
        title: cleanTitle,
        completion_note: t.completion_note || null,
      }, { note: t.completion_note || '' });
    } else {
      track('edit_inline');
      await maybeAutoMove();
    }
  } catch (e) {
    fail(e);
  }
}

function buildInlineEditor(t) {
  const wrap = document.createElement('div');
  wrap.className = 'inline-editor';

  const mkLabel = (text, input) => {
    const l = document.createElement('label');
    l.append(text, input);
    return l;
  };

  const titleIn = document.createElement('input');
  titleIn.value = t.title;
  titleIn.title = 'Task title';

  const dueIn = document.createElement('input');
  dueIn.type = 'date';
  dueIn.value = t.due_date || '';

  const timeIn = document.createElement('input');
  timeIn.type = 'time';
  timeIn.value = t.due_time || '';

  const quadSel = document.createElement('select');
  for (const q of QUADRANTS) {
    const o = document.createElement('option');
    o.value = q.value;
    o.textContent = q.label;
    quadSel.appendChild(o);
  }
  quadSel.value = quadrantValue(t);

  const catSel = document.createElement('select');
  const noneOpt = document.createElement('option');
  noneOpt.value = '';
  noneOpt.textContent = 'No category';
  catSel.appendChild(noneOpt);
  for (const c of CATEGORY_TAGS) {
    const o = document.createElement('option');
    o.value = c;
    o.textContent = c;
    catSel.appendChild(o);
  }
  catSel.value = categoryNameFor(t);

  const doneWrap = document.createElement('label');
  doneWrap.className = 'inline completed-toggle';
  const doneCb = document.createElement('input');
  doneCb.type = 'checkbox';
  doneCb.id = `inline-done-${t.id}`;
  doneCb.checked = t.completed;
  doneWrap.append(doneCb, 'Completed');

  const statusSel = document.createElement('select');
  for (const [val, lbl] of [
    ['', 'Active'],
    ['completed', 'Completed'],
    ['too_big', 'Too big'],
    ['paused', 'Paused (needs note)'],
    ['dropped', 'Dropped'],
  ]) {
    const o = document.createElement('option');
    o.value = val;
    o.textContent = lbl;
    if (val === 'completed') o.disabled = true;
    statusSel.appendChild(o);
  }
  const statusNoteIn = document.createElement('input');
  statusNoteIn.placeholder = 'Status note (required for Paused)';
  statusNoteIn.value = t.status_note || '';
  statusNoteIn.title = 'Short status note';
  const syncList = () => {
    if (doneCb.checked) {
      statusSel.value = 'completed';
      statusSel.disabled = true;
      statusNoteIn.disabled = true;
      statusNoteIn.removeAttribute('list');
      return;
    }
    statusSel.disabled = false;
    statusNoteIn.disabled = false;
    if (statusSel.value === 'completed') statusSel.value = '';
    if (statusSel.value === 'paused') statusNoteIn.setAttribute('list', 'paused-suggestions');
    else if (statusSel.value === 'dropped') statusNoteIn.setAttribute('list', 'dropped-suggestions');
    else statusNoteIn.removeAttribute('list');
  };
  statusSel.value = t.completed ? 'completed' : t.work_status || '';
  doneCb.addEventListener('change', syncList);
  statusSel.addEventListener('change', syncList);
  syncList();

  const why = document.createElement('div');
  why.className = 'ie-why';
  const refreshWhy = () => {
    why.textContent = '';
    const sug = classifySuggestion(catSel.value, dueIn.value);
    const [u, i] = quadSel.value.split(',').map((v) => v === '1');
    const diff = sug.urgent !== u || sug.important !== i;
    const sugQuad = QUADRANTS.find(
      (q) => q.urgent === sug.urgent && q.important === sug.important
    );
    const span = document.createElement('span');
    span.textContent = `Why: ${sug.reason}${diff && sugQuad ? ` Suggested: ${sugQuad.label}.` : ''}`;
    why.appendChild(span);
    if (diff && sugQuad) {
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = 'Use suggested';
      b.title = `Set quadrant to ${sugQuad.label}`;
      b.addEventListener('click', () => {
        quadSel.value = sugQuad.value;
        refreshWhy();
      });
      why.appendChild(b);
    }
  };
  for (const el of [dueIn, quadSel, catSel]) {
    el.addEventListener('change', refreshWhy);
  }
  refreshWhy();

  const actions = document.createElement('div');
  actions.className = 'ie-actions';
  const save = document.createElement('button');
  save.type = 'button';
  save.className = 'primary';
  save.textContent = 'Save';
  save.addEventListener('click', () =>
    saveInlineEditor(
      t,
      titleIn.value,
      dueIn.value,
      timeIn.value,
      quadSel.value,
      doneCb.checked,
      catSel.value,
      statusSel.value,
      statusNoteIn.value
    )
  );
  const cancel = document.createElement('button');
  cancel.type = 'button';
  cancel.textContent = 'Cancel';
  cancel.addEventListener('click', () => {
    state.inlineEditId = null;
    render();
  });
  const more = document.createElement('button');
  more.type = 'button';
  more.textContent = 'Notes, subtasks, tags…';
  more.title = 'Open full editor for notes, subtasks and all tags';
  more.addEventListener('click', () => {
    state.inlineEditId = null;
    render();
    openEditor(t);
  });
  actions.append(save, cancel, more, document.createElement('span'));

  wrap.append(
    mkLabel('Title', titleIn),
    mkLabel('Due date', dueIn),
    mkLabel('Time', timeIn),
    mkLabel('Quadrant', quadSel),
    mkLabel('Category', catSel),
    doneWrap,
    mkLabel('Status', statusSel),
    mkLabel('Status note', statusNoteIn),
    why,
    actions
  );
  return wrap;
}

function renderList() {
  const rowsEl = $('list-rows');
  rowsEl.textContent = '';
  const tasks = sortTasks(
    state.tasks.filter((t) => matchesFilters(t) && matchesListStatus(t))
  );
  if (!tasks.length) {
    const empty = document.createElement('div');
    empty.className = 'empty';
    empty.textContent = 'No tasks match.';
    rowsEl.appendChild(empty);
  }
  for (const t of tasks) {
    const row = document.createElement('div');
    row.className =
      'row' +
      (t.completed ? ' completed' : '') +
      (state.selected.has(t.id) ? ' selected' : '');

    const sel = document.createElement('input');
    sel.type = 'checkbox';
    sel.checked = state.selected.has(t.id);
    sel.title = 'Select for bulk tagging';
    sel.setAttribute('aria-label', `Select ${t.title}`);
    sel.addEventListener('change', () => {
      if (sel.checked) state.selected.add(t.id);
      else state.selected.delete(t.id);
      row.classList.toggle('selected', sel.checked);
      updateBulkCount();
    });

    const expanded = state.inlineEditId === t.id;
    const title = document.createElement('button');
    title.type = 'button';
    title.className = 'row-title';
    title.textContent = `${expanded ? '▾' : '▸'} ${t.title}`;
    title.title = 'Click to expand/edit inline';
    title.setAttribute('aria-expanded', expanded ? 'true' : 'false');
    title.addEventListener('click', () => {
      state.inlineEditId = expanded ? null : t.id;
      render();
    });

    const meta = document.createElement('span');
    meta.className = 'meta';
    meta.textContent = quadrantLabel(t);

    const doneLabel = document.createElement('label');
    doneLabel.className = 'done-label';
    const done = document.createElement('input');
    done.type = 'checkbox';
    done.checked = t.completed;
    done.addEventListener('change', () => toggleComplete(t, done.checked));
    doneLabel.append(done, 'Done');

    row.append(sel, title, meta, moveSelect(t));
    if (t.subtasks && t.subtasks.length) {
      const done = t.subtasks.filter((s) => s.done).length;
      const chip = document.createElement('span');
      chip.className = 'subtask-chip';
      chip.textContent = `${done}/${t.subtasks.length} steps`;
      row.appendChild(chip);
    }
    if (t.is_inbox) {
      const chip = document.createElement('span');
      chip.className = 'chip uncategorised';
      chip.textContent = 'Inbox';
      chip.title = 'Not triaged yet — triage from Today';
      row.appendChild(chip);
    }
    if (isUncategorised(t)) {
      const chip = document.createElement('span');
      chip.className = 'chip uncategorised';
      chip.textContent = 'Uncategorised';
      row.appendChild(chip);
    }
    if (t.work_status) {
      const chip = document.createElement('span');
      chip.className = 'chip status-chip';
      chip.textContent = statusLabel(t.work_status);
      chip.title = t.status_note || '';
      row.appendChild(chip);
    }
    if (state.sortBy === 'manual') {
      const btns = document.createElement('span');
      btns.className = 'reorder-btns';
      const up = document.createElement('button');
      up.type = 'button';
      up.textContent = '↑';
      up.title = 'Move up';
      up.addEventListener('click', () => reorderTask(t, -1));
      const down = document.createElement('button');
      down.type = 'button';
      down.textContent = '↓';
      down.title = 'Move down';
      down.addEventListener('click', () => reorderTask(t, 1));
      btns.append(up, down);
      row.appendChild(btns);
    }
    const due = dueChip(t);
    if (due) row.appendChild(due);
    if (t.tags.length) row.appendChild(tagChips(t));
    row.appendChild(doneLabel);
    if (expanded) row.appendChild(buildInlineEditor(t));
    rowsEl.appendChild(row);
  }
}

function updateBulkCount() {
  $('selected-count').textContent = `${state.selected.size} selected`;
}

function fillTagSelect(sel, firstLabel, preserveCurrent) {
  const current = preserveCurrent ? sel.value : '';
  sel.textContent = '';
  const first = document.createElement('option');
  first.value = '';
  first.textContent = firstLabel;
  sel.appendChild(first);
  for (const tag of state.tags) {
    const opt = document.createElement('option');
    opt.value = tag.id;
    opt.textContent = tag.name;
    sel.appendChild(opt);
  }
  if (current && [...sel.options].some((o) => o.value === current)) sel.value = current;
}

function renderTagSelects() {
  const tagFilter = $('tag-filter');
  fillTagSelect(tagFilter, 'All tags', true);
  const uncatOpt = document.createElement('option');
  uncatOpt.value = '__uncategorised__';
  uncatOpt.textContent = 'Uncategorised';
  tagFilter.appendChild(uncatOpt);
  if (tagFilter.value !== state.tagFilter) {
    state.tagFilter = [...tagFilter.options].some((o) => o.value === state.tagFilter)
      ? state.tagFilter
      : '';
  }
  tagFilter.value = state.tagFilter;
  fillTagSelect($('bulk-tag'), 'Choose tag…', true);
  fillTagSelect($('import-tag'), 'None', true);
}

function setView(view) {
  const views = ['today', 'matrix', 'list', 'work', 'calendar', 'review'];
  if (!views.includes(view)) return;
  if (state.view && state.view !== view) {
    state.viewScroll = state.viewScroll || {};
    state.viewScroll[state.view] = window.scrollY;
  }
  state.view = view;
  render();
  const y = (state.viewScroll && state.viewScroll[view]) || 0;
  window.requestAnimationFrame(() => window.scrollTo(0, y));
  const section = $(view);
  if (section) {
    section.classList.remove('view-enter');
    void section.offsetWidth;
    section.classList.add('view-enter');
  }
  if (!location.hash.endsWith(`#${view}`)) {
    history.replaceState(null, '', `#${view}`);
  }
}

function focusInWork(taskId, { pickedIds = [taskId], returnTo = 'matrix' } = {}) {
  if (!taskId) return;
  const ids = Array.isArray(pickedIds) && pickedIds.length ? [...pickedIds] : [taskId];
  if (!ids.includes(taskId)) ids.unshift(taskId);
  state.workPicked = ids;
  state.workQueue = 'picked';
  $('work-queue').value = 'picked';
  state.workReturnView = returnTo;
  const queue = workQueueTasks();
  const idx = queue.findIndex((x) => x.id === taskId);
  state.workIndex = idx >= 0 ? idx : 0;
  setView('work');
}

function render() {
  for (const v of ['today', 'matrix', 'list', 'work', 'calendar', 'review']) {
    $(v).classList.toggle('hidden', state.view !== v);
    $(`view-${v}`).classList.toggle('active', state.view === v);
  }
  for (const btn of document.querySelectorAll('#mobile-nav button')) {
    btn.classList.toggle('active', btn.dataset.view === state.view);
  }
  const contextBar = $('context-bar');
  if (contextBar) {
    const showContext = state.view === 'matrix' || state.view === 'list';
    contextBar.classList.toggle('hidden', !showContext);
    contextBar.setAttribute('aria-hidden', showContext ? 'false' : 'true');
  }
  updateAuditReminder();
  if (state.lastTrackedView !== state.view) {
    state.lastTrackedView = state.view;
    track(`view_${state.view}`);
  }
  if (state.view === 'today') renderToday();
  else if (state.view === 'matrix') renderMatrix();
  else if (state.view === 'list') renderList();
  else if (state.view === 'work') renderWork();
  else if (state.view === 'calendar') renderCalendar();
  else renderReview();
  updateBulkCount();
}

async function refresh() {
  const week = weekStartStr();
  const [tasks, tags, stats, timer, timeEntries, weekly, backups] = await Promise.all([
    api('GET', '/api/tasks'),
    api('GET', '/api/tags'),
    api('GET', '/api/stats'),
    api('GET', '/api/timer'),
    api('GET', '/api/time_entries'),
    api('GET', `/api/weekly-review/${week}`),
    api('GET', '/api/backups').catch(() => null),
  ]);
  state.tasks = tasks;
  state.tags = tags;
  state.stats = stats;
  state.activeTimer = timer;
  state.timeEntries = timeEntries || [];
  state.backups = backups;
  state.weekly = {
    week_start: weekly.week_start || week,
    state: weekly.state && typeof weekly.state === 'object' ? weekly.state : {},
  };
  const ids = new Set(tasks.map((t) => t.id));
  state.selected = new Set([...state.selected].filter((id) => ids.has(id)));
  if (
    state.tagFilter &&
    state.tagFilter !== '__uncategorised__' &&
    !tags.some((t) => t.id === state.tagFilter)
  ) {
    state.tagFilter = '';
  }
  renderTagSelects();
  let totalsTaskId = state.activeTimer ? state.activeTimer.task_id : null;
  if (!totalsTaskId && state.view === 'work') {
    const q = workQueueTasks();
    if (q[state.workIndex]) totalsTaskId = q[state.workIndex].id;
  }
  if (totalsTaskId) await loadTimeTotals(totalsTaskId);
  else state.timeTotals = null;
  render();
  renderSettingsBackups();
  if ($('tags-dialog').open) renderTagRows();
}

function renderEditorSubtasks() {
  const wrap = $('edit-subtasks');
  wrap.textContent = '';
  if (!state.editingSubtasks.length) {
    const hint = document.createElement('div');
    hint.className = 'hint-text';
    hint.textContent = 'No subtasks yet — break the task into steps.';
    wrap.appendChild(hint);
  }
  state.editingSubtasks.forEach((sub, idx) => {
    const row = document.createElement('div');
    row.className = 'subtask-row';
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.checked = sub.done;
    cb.title = 'Done';
    cb.addEventListener('change', () => {
      sub.done = cb.checked;
    });
    const text = document.createElement('input');
    text.type = 'text';
    text.value = sub.title;
    text.placeholder = 'Subtask';
    text.addEventListener('input', () => {
      sub.title = text.value;
    });
    const up = document.createElement('button');
    up.type = 'button';
    up.textContent = '↑';
    up.title = 'Move subtask up';
    up.addEventListener('click', () => {
      if (idx === 0) return;
      const tmp = state.editingSubtasks[idx - 1];
      state.editingSubtasks[idx - 1] = state.editingSubtasks[idx];
      state.editingSubtasks[idx] = tmp;
      track('step_reorder');
      renderEditorSubtasks();
    });
    const down = document.createElement('button');
    down.type = 'button';
    down.textContent = '↓';
    down.title = 'Move subtask down';
    down.addEventListener('click', () => {
      if (idx === state.editingSubtasks.length - 1) return;
      const tmp = state.editingSubtasks[idx + 1];
      state.editingSubtasks[idx + 1] = state.editingSubtasks[idx];
      state.editingSubtasks[idx] = tmp;
      track('step_reorder');
      renderEditorSubtasks();
    });
    const takeOut = document.createElement('button');
    takeOut.type = 'button';
    takeOut.className = 'take-out-btn';
    takeOut.textContent = 'Pull out';
    takeOut.title = 'Turn this subtask back into its own task';
    takeOut.addEventListener('click', () => takeOutSubtask(sub, idx));
    const del = document.createElement('button');
    del.type = 'button';
    del.className = 'danger';
    del.textContent = '✕';
    del.title = 'Remove subtask';
    del.addEventListener('click', () => {
      state.editingSubtasks.splice(idx, 1);
      renderEditorSubtasks();
    });
    const arrows = document.createElement('span');
    arrows.className = 'subtask-move';
    arrows.append(up, down);
    row.append(cb, text, arrows, takeOut, del);
    wrap.appendChild(row);
  });
}

function addSubtaskFromInput() {
  const input = $('subtask-new');
  const title = input.value.trim();
  if (!title) return;
  state.editingSubtasks.push({ id: null, title, done: false });
  input.value = '';
  renderEditorSubtasks();
}

async function moveSubtaskOrder(parent, sub, dir) {
  const arr = [...(parent.subtasks || [])].sort(
    (a, b) => (a.position ?? 0) - (b.position ?? 0) || a.id.localeCompare(b.id)
  );
  const idx = arr.findIndex((x) => x.id === sub.id);
  const j = idx + dir;
  if (idx < 0 || j < 0 || j >= arr.length) return;
  const oldPositions = arr.map((x) => ({ id: x.id, position: x.position }));
  [arr[idx], arr[j]] = [arr[j], arr[idx]];
  try {
    for (let i = 0; i < arr.length; i++) {
      await api('PATCH', `/api/subtasks/${arr[i].id}`, { position: i });
    }
    pushUndo('reorder steps', async () => {
      for (const o of oldPositions) {
        await api('PATCH', `/api/subtasks/${o.id}`, { position: o.position });
      }
    });
    track('step_reorder');
    await refresh();
  } catch (e) {
    fail(e);
  }
}

async function pullOutSubtask(parent, sub) {
  try {
    const created = await api('POST', '/api/tasks', {
      title: sub.title,
      due_date: parent.due_date || null,
      due_time: parent.due_time || null,
      is_urgent: parent.is_urgent,
      is_important: parent.is_important,
    });
    for (const tag of parent.tags || []) {
      await api('POST', '/api/tasks/bulk_tags', {
        task_ids: [created.id],
        tag_id: tag.id,
        action: 'add',
      }).catch(() => {});
    }
    await api('DELETE', `/api/subtasks/${sub.id}`);
    pushUndo('pull subtask out', async () => {
      await api('DELETE', `/api/tasks/${created.id}`);
      const restored = await api('POST', `/api/tasks/${parent.id}/subtasks`, {
        title: sub.title,
      });
      if (sub.done) await api('PATCH', `/api/subtasks/${restored.id}`, { done: true });
    });
    track('pull_out_step');
    await refresh();
    toast(`Pulled "${sub.title}" out as its own task`);
  } catch (e) {
    fail(e);
  }
}

async function takeOutSubtask(sub, idx) {
  const parentId = state.editingId;
  const title = (sub.title || '').trim();
  if (!title) {
    toast('Give the subtask a title first');
    return;
  }
  try {
    const [urgent, important] = $('edit-quadrant').value.split(',').map((v) => v === '1');
    const created = await api('POST', '/api/tasks', {
      title,
      due_date: $('edit-due').value || null,
      due_time: $('edit-due-time').value || null,
      is_urgent: urgent,
      is_important: important,
    });
    const checkedTags = [...document.querySelectorAll('.edit-tag-check')]
      .filter((cb) => cb.checked)
      .map((cb) => cb.value);
    for (const tagId of checkedTags) {
      await api('POST', '/api/tasks/bulk_tags', {
        task_ids: [created.id],
        tag_id: tagId,
        action: 'add',
      }).catch(() => {});
    }
    if (sub.id) {
      await api('DELETE', `/api/subtasks/${sub.id}`);
      state.editingOriginalSubtasks.delete(sub.id);
    }
    state.editingSubtasks.splice(idx, 1);
    pushUndo('take subtask out', async () => {
      await api('DELETE', `/api/tasks/${created.id}`);
      if (parentId) {
        const restored = await api('POST', `/api/tasks/${parentId}/subtasks`, { title });
        if (sub.done) await api('PATCH', `/api/subtasks/${restored.id}`, { done: true });
        state.editingSubtasks.push({ id: restored.id, title, done: !!sub.done });
        state.editingOriginalSubtasks.set(restored.id, {
          title,
          done: !!sub.done,
          position: state.editingSubtasks.length - 1,
        });
      } else {
        state.editingSubtasks.splice(Math.min(idx, state.editingSubtasks.length), 0, {
          title,
          done: !!sub.done,
        });
      }
      renderEditorSubtasks();
    });
    renderEditorSubtasks();
    track('pull_out_step');
    await refresh();
    toast(`Took "${title}" out as its own task`);
  } catch (e) {
    fail(e);
  }
}

async function persistSubtasks(taskId) {
  const original = state.editingOriginalSubtasks;
  const currentIds = new Set(
    state.editingSubtasks.filter((s) => s.id).map((s) => s.id)
  );
  for (const id of original.keys()) {
    if (!currentIds.has(id)) await api('DELETE', `/api/subtasks/${id}`);
  }
  for (let idx = 0; idx < state.editingSubtasks.length; idx++) {
    const sub = state.editingSubtasks[idx];
    const title = sub.title.trim();
    if (!title) continue;
    if (sub.id) {
      const orig = original.get(sub.id);
      const patch = {};
      if (orig && (orig.title !== title || orig.done !== sub.done)) {
        patch.title = title;
        patch.done = sub.done;
      }
      if (orig && orig.position !== idx) {
        patch.position = idx;
      }
      if (Object.keys(patch).length) {
        await api('PATCH', `/api/subtasks/${sub.id}`, patch);
      }
    } else {
      const created = await api('POST', `/api/tasks/${taskId}/subtasks`, { title });
      await api('PATCH', `/api/subtasks/${created.id}`, {
        done: sub.done,
        position: idx,
      });
    }
  }
}

function openEditor(t) {
  state.editingSubtasks = t
    ? t.subtasks.map((s) => ({ id: s.id, title: s.title, done: s.done }))
    : [];
  state.editingOriginalSubtasks = new Map(
    t
      ? t.subtasks.map((s, idx) => [s.id, { title: s.title, done: s.done, position: idx }])
      : []
  );
  if (t) {
    state.editingId = t.id;
    state.editingCompleted = !!t.completed;
    state.editingStatus = t.work_status || '';
    state.editingStatusNote = t.status_note || null;
    state.editingOriginalTags = new Set(t.tags.map((g) => g.id));
    $('editor-heading').textContent = 'Edit task';
    $('edit-title').value = t.title;
    $('edit-notes').value = t.notes || '';
    $('edit-due').value = t.due_date || '';
    $('edit-due-time').value = t.due_time || '';
    $('edit-quadrant').value = quadrantValue(t);
    $('edit-completed').checked = t.completed;
    $('edit-inbox').checked = !!t.is_inbox;
    $('edit-completion-note').value = t.completion_note || '';
    $('edit-status').value = t.work_status || '';
    $('edit-status-note').value = t.status_note || '';
    syncEditorStatusList();
    $('edit-delete').classList.remove('hidden');
    $('edit-work-btn').classList.remove('hidden');
  } else {
    state.editingId = null;
    state.editingCompleted = false;
    state.editingStatus = '';
    state.editingStatusNote = null;
    state.editingOriginalTags = new Set();
    $('editor-heading').textContent = 'New task';
    $('edit-title').value = '';
    $('edit-notes').value = '';
    $('edit-due').value = '';
    $('edit-due-time').value = '';
    $('edit-quadrant').value = '0,1';
    $('edit-completed').checked = false;
    $('edit-inbox').checked = false;
    $('edit-completion-note').value = '';
    $('edit-status').value = '';
    $('edit-status-note').value = '';
    syncEditorStatusList();
    $('edit-delete').classList.add('hidden');
    $('edit-work-btn').classList.add('hidden');
  }
  const savedTags = t ? new Set(t.tags.map((g) => g.id)) : new Set();
  const tagBox = $('edit-tags');
  tagBox.textContent = '';
  if (!state.tags.length) {
    const span = document.createElement('span');
    span.className = 'hint-text';
    span.textContent = 'No tags yet — add some in Tags.';
    tagBox.appendChild(span);
  }
  for (const tag of state.tags) {
    const label = document.createElement('label');
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.value = tag.id;
    cb.checked = savedTags.has(tag.id);
    cb.className = 'edit-tag-check';
    label.append(cb, tag.name);
    tagBox.appendChild(label);
  }
  $('subtask-new').value = '';
  renderEditorSubtasks();
  updateEditorWhy();
  const isMobile = window.matchMedia('(max-width: 640px)').matches;
  const hasExtra = !!(t && (t.notes || t.completion_note || t.work_status || t.status_note || (t.subtasks && t.subtasks.length)));
  $('editor-more').open = hasExtra;
  $('editor').showModal();
  if (!isMobile) $('edit-title').focus();
}

function syncEditorStatusList() {
  const el = $('edit-status-note');
  const sel = $('edit-status');
  if (!el || !sel) return;
  const completed = $('edit-completed').checked;
  if (completed) {
    sel.value = 'completed';
    sel.disabled = true;
    el.disabled = true;
    el.removeAttribute('list');
    return;
  }
  sel.disabled = false;
  el.disabled = false;
  if (sel.value === 'completed') sel.value = '';
  const status = sel.value;
  if (status === 'paused') el.setAttribute('list', 'paused-suggestions');
  else if (status === 'dropped') el.setAttribute('list', 'dropped-suggestions');
  else el.removeAttribute('list');
}

function editorCategory() {
  for (const cb of document.querySelectorAll('.edit-tag-check')) {
    if (!cb.checked) continue;
    const tag = state.tags.find((g) => g.id === cb.value);
    if (tag && CATEGORY_TAGS.includes(tag.name)) return tag.name;
  }
  return '';
}

function updateEditorWhy() {
  const box = $('edit-why');
  if (!box) return;
  const cat = editorCategory();
  const dueV = $('edit-due').value;
  const [u, i] = $('edit-quadrant').value.split(',').map((v) => v === '1');
  const sug = classifySuggestion(cat, dueV);
  const diff = sug.urgent !== u || sug.important !== i;
  const sugQuad = QUADRANTS.find(
    (q) => q.urgent === sug.urgent && q.important === sug.important
  );
  box.textContent = `Why: ${sug.reason}${diff && sugQuad ? ` Suggested: ${sugQuad.label}.` : ''}`;
  const apply = $('edit-apply-suggestion');
  apply.classList.toggle('hidden', !(diff && sugQuad));
  apply.dataset.quad = sugQuad ? sugQuad.value : '';
}

async function saveEditor() {
  const title = $('edit-title').value.trim();
  if (!title) {
    toast('Title is required');
    $('edit-title').focus();
    return;
  }
  const [urgent, important] = $('edit-quadrant').value.split(',').map((v) => v === '1');
  const dueRaw = $('edit-due').value;
  const dueTimeRaw = $('edit-due-time').value;
  const notes = $('edit-notes').value;
  const completionNote = $('edit-completion-note').value.trim();
  const completedChecked = $('edit-completed').checked;
  const inboxChecked = $('edit-inbox').checked;
  const wasCompleted = state.editingCompleted;
  const newlyComplete = completedChecked && !wasCompleted;
  const completedForSave = wasCompleted && completedChecked;
  const statusValRaw = $('edit-status').value;
  const statusVal = completedForSave
    ? ''
    : newlyComplete
      ? state.editingStatus || ''
      : statusValRaw === 'completed'
        ? ''
        : statusValRaw;
  const statusNoteVal = completedForSave
    ? ''
    : newlyComplete
      ? state.editingStatusNote || ''
      : $('edit-status-note').value.trim();
  if (!completedForSave && !newlyComplete && statusVal === 'paused' && !statusNoteVal) {
    toast('Status note is required for Paused');
    return;
  }
  const checked = new Set(
    [...document.querySelectorAll('.edit-tag-check')]
      .filter((cb) => cb.checked)
      .map((cb) => cb.value)
  );
  try {
    if (state.editingId) {
      const id = state.editingId;
      state.lastSavedTaskId = id;
      await api('PATCH', `/api/tasks/${id}`, {
        title,
        notes,
        due_date: dueRaw ? dueRaw : null,
        due_time: dueTimeRaw ? dueTimeRaw : null,
        is_urgent: urgent,
        is_important: important,
        completed: completedForSave,
        completion_note: completionNote ? completionNote : null,
        work_status: statusVal || null,
        status_note: statusNoteVal || null,
        is_inbox: inboxChecked,
      });
      const added = [...checked].filter((g) => !state.editingOriginalTags.has(g));
      const removed = [...state.editingOriginalTags].filter((g) => !checked.has(g));
      for (const tagId of added) {
        await api('POST', '/api/tasks/bulk_tags', { task_ids: [id], tag_id: tagId, action: 'add' });
      }
      for (const tagId of removed) {
        await api('POST', '/api/tasks/bulk_tags', { task_ids: [id], tag_id: tagId, action: 'remove' });
      }
      await persistSubtasks(id);
    } else {
      const created = await api('POST', '/api/tasks', {
        title,
        notes,
        due_date: dueRaw ? dueRaw : null,
        due_time: dueTimeRaw ? dueTimeRaw : null,
        is_urgent: urgent,
        is_important: important,
        completed: completedForSave,
        completion_note: completionNote ? completionNote : null,
        is_inbox: inboxChecked,
      });
      state.lastSavedTaskId = created.id;
      for (const tagId of checked) {
        await api('POST', '/api/tasks/bulk_tags', { task_ids: [created.id], tag_id: tagId, action: 'add' });
      }
      if (statusVal || statusNoteVal) {
        await api('PATCH', `/api/tasks/${created.id}`, {
          work_status: statusVal || null,
          status_note: statusNoteVal || null,
        });
      }
      await persistSubtasks(created.id);
    }
    $('editor').close();
    await refresh();
    await maybeAutoMove();
    if (newlyComplete) {
      const fresh = state.tasks.find((x) => x.id === state.lastSavedTaskId);
      const base = fresh || {
        id: state.lastSavedTaskId,
        title,
        completion_note: completionNote || null,
        work_status: state.editingStatus || '',
        status_note: state.editingStatusNote || null,
        completed: false,
      };
      if (base.id) openCompleteDialog(base);
    }
  } catch (e) {
    fail(e);
  }
}

async function deleteEditingTask() {
  const id = state.editingId;
  if (!id) return;
  if (!confirm('Delete this task?')) return;
  try {
    await stopTimerIfTracking(id);
    await api('DELETE', `/api/tasks/${id}`);
    pushUndo('delete task', () => api('POST', `/api/tasks/${id}/restore`));
    $('editor').close();
    await refresh();
  } catch (e) {
    fail(e);
  }
}

async function bulkApply(action) {
  if (!state.selected.size) {
    toast('Select some tasks first');
    return;
  }
  const tagId = $('bulk-tag').value;
  if (!tagId) {
    toast('Choose a tag first');
    return;
  }
  const taskIds = [...state.selected];
  try {
    const res = await api('POST', '/api/tasks/bulk_tags', {
      task_ids: taskIds,
      tag_id: tagId,
      action,
    });
    pushUndo(`${action === 'add' ? 'tag' : 'untag'} tasks`, () =>
      api('POST', '/api/tasks/bulk_tags', {
        task_ids: taskIds,
        tag_id: tagId,
        action: action === 'add' ? 'remove' : 'add',
      })
    );
    state.selected.clear();
    await refresh();
    toast(`${action === 'add' ? 'Tagged' : 'Untagged'} ${res.updated} task(s)`);
  } catch (e) {
    fail(e);
  }
}

function renderTagRows() {
  const wrap = $('tag-rows');
  wrap.textContent = '';
  if (!state.tags.length) {
    const empty = document.createElement('div');
    empty.className = 'empty';
    empty.textContent = 'No tags yet.';
    wrap.appendChild(empty);
    return;
  }
  for (const tag of state.tags) {
    const row = document.createElement('div');
    row.className = 'tag-row';
    const input = document.createElement('input');
    input.value = tag.name;
    input.setAttribute('aria-label', `Rename ${tag.name}`);
    const save = document.createElement('button');
    save.type = 'button';
    save.textContent = 'Save';
    save.title = 'Rename tag';
    save.addEventListener('click', async () => {
      const name = input.value.trim();
      if (!name) {
        toast('Tag name is required');
        return;
      }
      try {
        await api('PATCH', `/api/tags/${tag.id}`, { name });
        await refresh();
      } catch (e) {
        fail(e);
      }
    });
    const del = document.createElement('button');
    del.type = 'button';
    del.className = 'danger';
    del.textContent = 'Delete';
    del.title = 'Delete tag (tasks are kept)';
    del.addEventListener('click', async () => {
      if (!confirm(`Delete tag "${tag.name}"? Tasks stay, the tag is removed from them.`)) return;
      try {
        await api('DELETE', `/api/tags/${tag.id}`);
        await refresh();
      } catch (e) {
        fail(e);
      }
    });
    row.append(input, save, del);
    wrap.appendChild(row);
  }
}

function parseCsvText(text) {
  const rows = [];
  let row = [];
  let field = '';
  let inQuotes = false;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (inQuotes) {
      if (ch === '"') {
        if (text[i + 1] === '"') {
          field += '"';
          i++;
        } else {
          inQuotes = false;
        }
      } else {
        field += ch;
      }
    } else if (ch === '"') {
      inQuotes = true;
    } else if (ch === ',') {
      row.push(field);
      field = '';
    } else if (ch === '\n' || ch === '\r') {
      if (ch === '\r' && text[i + 1] === '\n') i++;
      row.push(field);
      field = '';
      if (row.some((c) => c.trim() !== '')) rows.push(row);
      row = [];
    } else {
      field += ch;
    }
  }
  if (field !== '' || row.length) {
    row.push(field);
    if (row.some((c) => c.trim() !== '')) rows.push(row);
  }
  return rows;
}

function isValidDate(s) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(s)) return false;
  const d = new Date(`${s}T00:00:00`);
  return !Number.isNaN(d.getTime()) && localDateStr(d) === s;
}

function parsePasteLines(text) {
  const items = [];
  for (const raw of text.split(/\r?\n/)) {
    let line = raw.trim();
    if (!line) continue;
    line = line.replace(/^[-*]\s+/, '');
    line = line.replace(/^\[[ xX]\]\s*/, '');
    line = line.trim();
    if (!line) continue;
    items.push({ title: line, notes: '', due_date: null, quadrant: null, tags: [] });
  }
  return { items, errors: [] };
}

function parseCsvItems(text) {
  const rows = parseCsvText(text);
  const cols = { title: 0, notes: 1, due_date: 2, quadrant: 3, tags: 4, due_time: 5 };
  let start = 0;
  if (rows.length && String(rows[0][0] || '').trim().toLowerCase() === 'title') {
    rows[0].forEach((h, idx) => {
      const key = h.trim().toLowerCase();
      if (key in cols) cols[key] = idx;
    });
    start = 1;
  }
  const items = [];
  const errors = [];
  for (let r = start; r < rows.length; r++) {
    const row = rows[r];
    const get = (key) => {
      const idx = cols[key];
      return idx < row.length ? String(row[idx]).trim() : '';
    };
    const title = get('title');
    if (!title) {
      errors.push(`Row ${r + 1}: missing title`);
      continue;
    }
    const due = get('due_date');
    if (due && !isValidDate(due)) {
      errors.push(`Row ${r + 1}: bad due_date "${due}" (use YYYY-MM-DD)`);
      continue;
    }
    const quadRaw = get('quadrant').toLowerCase();
    let quadrant = null;
    if (quadRaw) {
      if (!QUADRANT_BY_TOKEN[quadRaw]) {
        errors.push(`Row ${r + 1}: unknown quadrant "${quadRaw}"`);
        continue;
      }
      quadrant = QUADRANT_BY_TOKEN[quadRaw];
    }
    const dueTime = get('due_time');
    if (dueTime && !/^([01]\d|2[0-3]):[0-5]\d$/.test(dueTime)) {
      errors.push(`Row ${r + 1}: bad due_time "${dueTime}" (use HH:MM)`);
      continue;
    }
    const tags = get('tags')
      .split(';')
      .map((t) => t.trim())
      .filter(Boolean);
    items.push({
      title,
      notes: get('notes'),
      due_date: due || null,
      due_time: dueTime || null,
      quadrant,
      tags,
    });
  }
  return { items, errors };
}

function buildImportPreview() {
  const errors = [];
  let rawItems = [];
  if (state.importTab === 'paste') {
    const parsed = parsePasteLines($('import-paste').value);
    rawItems = parsed.items;
    errors.push(...parsed.errors);
  } else if (state.importTab === 'csv') {
    const parsed = parseCsvItems($('import-csv').value);
    rawItems = parsed.items;
    errors.push(...parsed.errors);
  }
  const [defUrgent, defImportant] = $('import-quadrant').value.split(',').map((v) => v === '1');
  const newTag = $('import-new-tag').value.trim();
  const selectedTag = $('import-tag').selectedOptions[0];
  const defaultTag =
    newTag || (selectedTag && selectedTag.value ? selectedTag.textContent.trim() : '');
  const finalItems = rawItems.map((item) => {
    const [urgent, important] = item.quadrant || [defUrgent, defImportant];
    const tags = [...item.tags];
    if (defaultTag && !tags.some((t) => t === defaultTag)) tags.push(defaultTag);
    return {
      title: item.title,
      notes: item.notes,
      due_date: item.due_date,
      due_time: item.due_time || null,
      is_urgent: urgent,
      is_important: important,
      tags,
    };
  });
  state.importItems = finalItems;
  state.importErrors = errors;
  renderImportPreview();
}

function renderImportPreview() {
  const el = $('import-preview');
  el.textContent = '';
  if (state.importErrors.length) {
    for (const msg of state.importErrors) {
      const div = document.createElement('div');
      div.className = 'preview-error';
      div.textContent = msg;
      el.appendChild(div);
    }
  }
  if (!state.importItems.length) {
    if (!state.importErrors.length) {
      const div = document.createElement('div');
      div.className = 'hint-text';
      div.textContent = 'Nothing to import yet — paste some rows above.';
      el.appendChild(div);
    }
    $('import-submit').disabled = true;
    return;
  }
  const count = document.createElement('div');
  count.className = 'preview-count';
  count.textContent = `${state.importItems.length} task(s) ready to import`;
  el.appendChild(count);
  for (const item of state.importItems.slice(0, 50)) {
    const row = document.createElement('div');
    row.className = 'preview-item';
    const title = document.createElement('span');
    title.className = 'p-title';
    title.textContent = item.title;
    const meta = document.createElement('span');
    meta.className = 'p-meta';
    const quad = QUADRANTS.find(
      (q) => q.urgent === item.is_urgent && q.important === item.is_important
    );
    const bits = [quad ? quad.label : ''];
    if (item.due_date) bits.push(item.due_time ? `${item.due_date} ${item.due_time}` : item.due_date);
    if (item.tags.length) bits.push(item.tags.map((t) => `#${t}`).join(' '));
    meta.textContent = bits.filter(Boolean).join(' · ');
    row.append(title, meta);
    el.appendChild(row);
  }
  if (state.importItems.length > 50) {
    const more = document.createElement('div');
    more.className = 'p-meta';
    more.textContent = `…and ${state.importItems.length - 50} more`;
    el.appendChild(more);
  }
  $('import-submit').disabled = state.importErrors.length > 0;
}

function openImportDialog() {
  state.importTab = 'paste';
  $('import-paste').value = '';
  $('import-csv').value = '';
  $('import-new-tag').value = '';
  $('import-tag').value = '';
  document.querySelectorAll('.tab').forEach((t) => {
    t.classList.toggle('active', t.dataset.importTab === 'paste');
  });
  for (const panel of document.querySelectorAll('[data-import-panel]')) {
    const name = panel.dataset.importPanel;
    const show = name === 'paste' || name === 'common';
    panel.classList.toggle('hidden', !show);
  }
  buildImportPreview();
  $('import-dialog').showModal();
}

function switchImportTab(tab) {
  state.importTab = tab;
  document.querySelectorAll('.tab').forEach((t) => {
    t.classList.toggle('active', t.dataset.importTab === tab);
  });
  for (const panel of document.querySelectorAll('[data-import-panel]')) {
    const name = panel.dataset.importPanel;
    const show = tab === 'paste'
      ? name === 'paste' || name === 'common'
      : name === 'csv' || name === 'common';
    panel.classList.toggle('hidden', !show);
  }
  buildImportPreview();
}

async function submitImport() {
  if (state.importErrors.length || !state.importItems.length) return;
  const btn = $('import-submit');
  btn.disabled = true;
  try {
    const res = await api('POST', '/api/import/tasks', { items: state.importItems });
    track('import_tasks');
    $('import-dialog').close();
    toast(`Imported ${res.imported} task(s)`);
    await refresh();
    await maybeAutoMove();
  } catch (e) {
    fail(e);
    btn.disabled = false;
  }
}

async function syncJoplin() {
  const btn = $('sync-joplin-btn');
  const status = $('joplin-status');
  btn.disabled = true;
  if (status) status.textContent = 'Syncing with Joplin…';
  try {
    const r = await api('POST', '/api/joplin/sync');
    track('joplin_sync');
    const msg = `Joplin: added ${r.added}, updated ${r.updated}, unlinked ${r.unlinked}`;
    if (status) status.textContent = msg;
    toast(msg);
    await refresh();
    await maybeAutoMove();
  } catch (e) {
    if (status) status.textContent = e.message || String(e);
    fail(e);
  } finally {
    btn.disabled = false;
  }
}

function autoMovePref() {
  const raw = localStorage.getItem('focusAutoMoveDays');
  if (raw === null) return 0;
  const n = parseInt(raw, 10);
  return Number.isNaN(n) ? 0 : n;
}

async function maybeAutoMove() {
  const days = autoMovePref();
  if (days < 0 || state.inAutoMove) return;
  state.inAutoMove = true;
  try {
    const res = await api('POST', '/api/auto-move', { window_days: days });
    if (res.moved > 0) {
      toast(`Auto-moved ${res.moved} task(s) to Do Now`);
      state.inAutoMove = false;
      await refresh();
      return;
    }
  } catch (_) {}
  state.inAutoMove = false;
}

async function reorderTask(t, dir) {
  const ordered = sortTasks(state.tasks);
  const idx = ordered.findIndex((x) => x.id === t.id);
  const j = idx + dir;
  if (idx < 0 || j < 0 || j >= ordered.length) return;
  const other = ordered[j];
  let posT = other.position;
  let posO = t.position;
  if (posT === posO) {
    posT = ordered.length + 1;
    posO = ordered.length;
  }
  try {
    await api('PATCH', `/api/tasks/${t.id}`, { position: posT });
    await api('PATCH', `/api/tasks/${other.id}`, { position: posO });
    await refresh();
  } catch (e) {
    fail(e);
  }
}

function addDaysStr(n) {
  const d = new Date(`${localDateStr()}T00:00:00`);
  d.setDate(d.getDate() + n);
  return localDateStr(d);
}

async function bulkPatch(patch, label) {
  if (!state.selected.size) {
    toast('Select some tasks first');
    return;
  }
  const ids = [...state.selected];
  const originals = ids
    .map((id) => state.tasks.find((t) => t.id === id))
    .filter(Boolean)
    .map((t) => ({ t, snapshot: { ...t } }));
  try {
    if (patch.completed && state.activeTimer && ids.includes(state.activeTimer.task_id)) {
      await stopTimerIfTracking(state.activeTimer.task_id);
    }
    for (const id of ids) await api('PATCH', `/api/tasks/${id}`, patch);
    pushUndo(`bulk ${label.toLowerCase()}`, async () => {
      for (const { snapshot } of originals) {
        const undoPatch = {};
        for (const key of Object.keys(patch)) undoPatch[key] = snapshot[key];
        await api('PATCH', `/api/tasks/${snapshot.id}`, undoPatch);
      }
    });
    state.selected.clear();
    await refresh();
    toast(`${label} ${ids.length} task(s)`);
  } catch (e) {
    fail(e);
  }
}

async function bulkMove() {
  const val = $('bulk-move').value;
  if (!val) {
    toast('Choose a quadrant first');
    return;
  }
  const [urgent, important] = val.split(',').map((v) => v === '1');
  await bulkPatch({ is_urgent: urgent, is_important: important }, 'Moved');
  $('bulk-move').value = '';
}

async function bulkReschedule() {
  const due = $('bulk-due').value;
  if (!due) {
    toast('Pick a due date first');
    return;
  }
  await bulkPatch({ due_date: due }, 'Rescheduled');
  $('bulk-due').value = '';
}

function workQueueTasks() {
  const today = localDateStr();
  const next7 = addDaysStr(7);
  const base = state.tasks.filter(
    (t) =>
      !t.completed &&
      !t.is_inbox &&
      (state.workQueue === 'picked' ? state.workPicked.includes(t.id) : matchesFilters(t, { contextual: false }))
  );
  const active = base.filter((t) => {
    if (state.workQueue === 'paused') return t.work_status === 'paused';
    return t.work_status !== 'paused' && t.work_status !== 'dropped';
  });
  const filtered = active.filter((t) => {
    if (state.workQueue === 'paused') return true;
    if (state.workQueue === 'overdue') return t.due_date && t.due_date < today;
    if (state.workQueue === 'today') return t.due_date === today;
    if (state.workQueue === 'next7') return t.due_date && t.due_date >= today && t.due_date <= next7;
    if (state.workQueue === 'nodue') return !t.due_date;
    return true;
  });
  return sortTasks(filtered);
}

async function startTimer(taskId) {
  try {
    await api('POST', '/api/timer/start', { task_id: taskId });
    track('timer_start');
    await refresh();
  } catch (e) {
    fail(e);
  }
}

async function stopTimer() {
  try {
    const r = await api('POST', '/api/timer/stop');
    const totals = r && r.task_id
      ? await api('GET', `/api/time_totals?task_id=${encodeURIComponent(r.task_id)}`).catch(() => null)
      : null;
    await refresh();
    if (r && r.seconds != null) {
      toast(
        totals
          ? `Tracked ${formatDuration(r.seconds)} · Today ${formatDuration(totals.today_seconds)} · This task ${formatDuration(totals.task_seconds)}`
          : `Tracked ${formatDuration(r.seconds)}`
      );
    }
  } catch (e) {
    fail(e);
  }
}

function updateTimerDisplay() {
  const el = $('work-elapsed');
  if (el) {
    const raw = el.dataset.startedAt.replace(/\.\d+/, '');
    const started = new Date(raw);
    if (!Number.isNaN(started.getTime())) {
      el.textContent = formatClock((Date.now() - started.getTime()) / 1000);
    }
  }
  const totalsEl = $('work-time-totals');
  if (!totalsEl) return;
  const t = state.timeTotals;
  if (!t || t.taskId !== totalsEl.dataset.taskId) return;
  const active = state.activeTimer;
  const delta = active && t.fetchedAt ? Math.max(0, (Date.now() - t.fetchedAt) / 1000) : 0;
  const today = (t.today_seconds || 0) + (active ? delta : 0);
  const task = (t.task_seconds || 0) + (active && active.task_id === totalsEl.dataset.taskId ? delta : 0);
  totalsEl.textContent = formatTotals(today, task);
}

async function rescheduleTask(t, due) {
  try {
    await api('PATCH', `/api/tasks/${t.id}`, { due_date: due || null });
    pushUndo('reschedule task', () =>
      api('PATCH', `/api/tasks/${t.id}`, {
        due_date: t.due_date,
        due_time: t.due_time,
      })
    );
    toast(due ? `Due ${due}` : 'Due date cleared');
    await refresh();
  } catch (e) {
    fail(e);
  }
}

async function workUndo() {
  if (!state.workLastDone) return;
  try {
    await api('PATCH', `/api/tasks/${state.workLastDone}`, { completed: false });
    state.workLastDone = null;
    await refresh();
    toast('Undone');
  } catch (e) {
    fail(e);
  }
}

async function setStatus(t, status, note) {
  const prevStatus = t.work_status || '';
  const prevNote = t.status_note || null;
  try {
    await api('PATCH', `/api/tasks/${t.id}`, {
      work_status: status || null,
      status_note: note || null,
    });
    pushUndo('change status', () =>
      api('PATCH', `/api/tasks/${t.id}`, {
        work_status: prevStatus || null,
        status_note: prevNote,
      })
    );
    state.statusPrompt = null;
    state.statusPromptTask = null;
    await refresh();
    toast(status ? `Status: ${statusLabel(status)}` : 'Status cleared');
  } catch (e) {
    fail(e);
  }
}

async function moveExistingAsStep(parent, child) {
  try {
    const createdIds = [];
    const prevStatus = parent.work_status || '';
    const prevStatusNote = parent.status_note || null;
    const first = await api('POST', `/api/tasks/${parent.id}/subtasks`, {
      title: child.title,
    });
    createdIds.push(first.id);
    for (const s of child.subtasks || []) {
      const cs = await api('POST', `/api/tasks/${parent.id}/subtasks`, {
        title: s.title,
      });
      createdIds.push(cs.id);
      if (s.done) await api('PATCH', `/api/subtasks/${cs.id}`, { done: true });
    }
    const oldParentNotes = parent.notes || '';
    const foldNotes = child.notes && child.notes.trim();
    if (foldNotes) {
      const newNotes = oldParentNotes
        ? `${oldParentNotes}\n\n${child.notes}`
        : child.notes;
      await api('PATCH', `/api/tasks/${parent.id}`, { notes: newNotes });
    }
    await api('DELETE', `/api/tasks/${child.id}`);
    await api('PATCH', `/api/tasks/${parent.id}`, {
      work_status: 'too_big',
      status_note: null,
    });
    pushUndo('move task into steps', async () => {
      await api('POST', `/api/tasks/${child.id}/restore`);
      for (const id of createdIds) {
        try {
          await api('DELETE', `/api/subtasks/${id}`);
        } catch (_) {}
      }
      await api('PATCH', `/api/tasks/${parent.id}`, {
        notes: oldParentNotes,
        work_status: prevStatus || null,
        status_note: prevStatusNote,
      });
    });
    track('nest_step');
    await refresh();
    toast(`Moved "${child.title}" into steps — Too big`);
  } catch (e) {
    fail(e);
  }
}

function workCompleteCurrent() {
  const tasks = workQueueTasks();
  const t = tasks[state.workIndex];
  if (!t) return;
  openCompleteDialog(t, { fromWork: true });
}

function workSkip(dir = 1) {
  const tasks = workQueueTasks();
  if (!tasks.length) return;
  if (tasks.length === 1) {
    toast('Last task in queue');
    return;
  }
  state.workIndex = (state.workIndex + dir + tasks.length) % tasks.length;
  renderWork();
}

function todayTitleButton(t, onClick) {
  const b = document.createElement('button');
  b.type = 'button';
  b.className = 'ti-title';
  b.textContent = t.title;
  b.title = 'Click to edit';
  b.addEventListener('click', onClick || (() => openEditor(t)));
  return b;
}

async function triageInboxTask(t, quadVal, category) {
  const [urgent, important] = quadVal.split(',').map((v) => v === '1');
  try {
    await api('PATCH', `/api/tasks/${t.id}`, {
      is_inbox: false,
      is_urgent: urgent,
      is_important: important,
    });
    if (category) {
      const tagId = await ensureTagId(category);
      await api('POST', '/api/tasks/bulk_tags', {
        task_ids: [t.id],
        tag_id: tagId,
        action: 'add',
      });
    }
    track('triage');
    await refresh();
    await maybeAutoMove();
    toast('Triaged');
  } catch (e) {
    fail(e);
  }
}

async function commitToday(t) {
  try {
    await api('PATCH', `/api/tasks/${t.id}`, { committed_for: localDateStr() });
    track('commit_today');
    await refresh();
    toast('Committed today');
  } catch (e) {
    fail(e);
  }
}

function renderToday() {
  const today = localDateStr();
  const now = new Date();
  $('today-date').textContent = now.toLocaleDateString(undefined, {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    year: 'numeric',
  });
  const inbox = state.tasks
    .filter((t) => !t.completed && t.is_inbox)
    .sort((a, b) => a.position - b.position);
  const visible = (t) =>
    !t.completed &&
    !t.is_inbox &&
    t.work_status !== 'dropped' &&
    t.work_status !== 'paused';
  const committed = state.tasks
    .filter((t) => visible(t) && t.committed_for && t.committed_for <= today)
    .sort(compareDue);
  const committedIds = new Set(committed.map((t) => t.id));
  const due = state.tasks
    .filter(
      (t) => visible(t) && t.due_date && t.due_date <= today && !committedIds.has(t.id)
    )
    .sort(compareDue);
  const pull = state.tasks
    .filter(
      (t) => visible(t) && t.is_important && !t.is_urgent && !t.committed_for
    )
    .sort(compareDue)
    .slice(0, 5);

  const countEl = $('today-commit-count');
  countEl.textContent = `${committed.length} / 3 committed`;
  countEl.classList.toggle('over', committed.length > 3);
  $('today-inbox-count').textContent = inbox.length ? `${inbox.length} waiting` : '';

  const committedEl = $('today-committed');
  committedEl.textContent = '';
  if (!committed.length) {
    const d = document.createElement('div');
    d.className = 'today-empty';
    d.textContent = 'Nothing committed yet. Commit up to 3 tasks from Due or Pull from Schedule.';
    committedEl.appendChild(d);
  }
  for (const t of committed) {
    const row = document.createElement('div');
    row.className = 'today-item';
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.checked = t.completed;
    cb.title = 'Mark complete';
    cb.addEventListener('change', () => toggleComplete(t, cb.checked));
    row.append(cb, todayTitleButton(t));
    const dueChipEl = dueChip(t);
    if (dueChipEl) row.appendChild(dueChipEl);
    if (t.committed_for < today) {
      const carry = document.createElement('span');
      carry.className = 'carry';
      carry.textContent = `carried over from ${t.committed_for}`;
      row.appendChild(carry);
    }
    if (t.completion_outcome) {
      const oc = document.createElement('span');
      oc.className = 'ti-meta';
      oc.textContent = t.completion_outcome;
      row.appendChild(oc);
    }
    const uncommit = document.createElement('button');
    uncommit.type = 'button';
    uncommit.textContent = 'Uncommit';
    uncommit.title = 'Remove from today’s commitments';
    uncommit.addEventListener('click', async () => {
      try {
        await api('PATCH', `/api/tasks/${t.id}`, { committed_for: null });
        await refresh();
      } catch (e) {
        fail(e);
      }
    });
    row.appendChild(uncommit);
    committedEl.appendChild(row);
  }

  const inboxEl = $('today-inbox');
  inboxEl.textContent = '';
  if (!inbox.length) {
    const d = document.createElement('div');
    d.className = 'today-empty';
    d.textContent = 'Inbox is clear.';
    inboxEl.appendChild(d);
  }
  for (const t of inbox) {
    const row = document.createElement('div');
    row.className = 'today-item';
    row.appendChild(todayTitleButton(t));
    const triageRow = document.createElement('div');
    triageRow.className = 'triage-row';
    const quadSel = document.createElement('select');
    quadSel.title = 'Quadrant after triage';
    for (const q of QUADRANTS) {
      const o = document.createElement('option');
      o.value = q.value;
      o.textContent = q.label;
      quadSel.appendChild(o);
    }
    quadSel.value = '0,1';
    const catSel = document.createElement('select');
    catSel.title = 'Category after triage';
    const noneOpt = document.createElement('option');
    noneOpt.value = '';
    noneOpt.textContent = 'No category';
    catSel.appendChild(noneOpt);
    for (const c of CATEGORY_TAGS) {
      const o = document.createElement('option');
      o.value = c;
      o.textContent = c;
      catSel.appendChild(o);
    }
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'primary';
    btn.textContent = 'Triage';
    btn.addEventListener('click', () => triageInboxTask(t, quadSel.value, catSel.value));
    triageRow.append(quadSel, catSel, btn);
    row.appendChild(triageRow);
    inboxEl.appendChild(row);
  }

  const dueEl = $('today-due');
  dueEl.textContent = '';
  if (!due.length) {
    const d = document.createElement('div');
    d.className = 'today-empty';
    d.textContent = 'Nothing due or overdue uncommitted.';
    dueEl.appendChild(d);
  }
  for (const t of due) {
    const row = document.createElement('div');
    row.className = 'today-item';
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.checked = false;
    cb.title = 'Mark complete';
    cb.addEventListener('change', () => toggleComplete(t, cb.checked));
    row.append(cb, todayTitleButton(t));
    const dc = dueChip(t);
    if (dc) row.appendChild(dc);
    const meta = document.createElement('span');
    meta.className = 'ti-meta';
    meta.textContent = quadrantLabel(t);
    row.appendChild(meta);
    const commit = document.createElement('button');
    commit.type = 'button';
    commit.textContent = 'Commit';
    commit.title = 'Add to today’s commitments';
    commit.addEventListener('click', () => commitToday(t));
    row.appendChild(commit);
    dueEl.appendChild(row);
  }

  const pullEl = $('today-pull');
  pullEl.textContent = '';
  if (!pull.length) {
    const d = document.createElement('div');
    d.className = 'today-empty';
    d.textContent = 'No uncommitted Schedule tasks.';
    pullEl.appendChild(d);
  }
  for (const t of pull) {
    const row = document.createElement('div');
    row.className = 'today-item';
    row.appendChild(todayTitleButton(t));
    const dc = dueChip(t);
    if (dc) row.appendChild(dc);
    const commit = document.createElement('button');
    commit.type = 'button';
    commit.textContent = 'Commit';
    commit.title = 'Add to today’s commitments';
    commit.addEventListener('click', () => commitToday(t));
    row.appendChild(commit);
    pullEl.appendChild(row);
  }
}

function renderWork() {
  const tasks = workQueueTasks();
  if (state.workIndex >= tasks.length) state.workIndex = Math.max(0, tasks.length - 1);
  $('work-progress').textContent = tasks.length
    ? `Task ${state.workIndex + 1} of ${tasks.length}`
    : 'Queue empty';
  $('work-progress-fill').style.width = tasks.length
    ? `${Math.round(((state.workIndex + 1) / tasks.length) * 100)}%`
    : '0%';
  $('work-undo').classList.toggle('hidden', !state.workLastDone);
  const panel = $('work-panel');
  panel.textContent = '';
  if (!tasks.length) {
    const empty = document.createElement('div');
    empty.className = 'empty';
    empty.textContent = 'All done in this queue.';
    if (state.activeTimer) {
      const tr = document.createElement('div');
      tr.className = 'work-timer work-empty-timer';
      const lbl = document.createElement('span');
      lbl.textContent = `Timer running: ${state.activeTimer.task_title}`;
      const stop = document.createElement('button');
      stop.type = 'button';
      stop.textContent = 'Stop timer';
      stop.addEventListener('click', stopTimer);
      tr.append(lbl, stop);
      empty.appendChild(tr);
    }
    const btns = document.createElement('div');
    btns.className = 'work-empty-actions';
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.textContent = 'Show all active tasks';
    btn.addEventListener('click', () => {
      state.workQueue = 'all';
      $('work-queue').value = 'all';
      state.workIndex = 0;
      renderWork();
    });
    const backMatrix = document.createElement('button');
    backMatrix.type = 'button';
    backMatrix.textContent = 'Back to Matrix';
    backMatrix.title = 'Return to the Matrix';
    backMatrix.addEventListener('click', () => setView('matrix'));
    btns.append(btn, backMatrix);
    if (state.workReturnView === 'today') {
      const backToday = document.createElement('button');
      backToday.type = 'button';
      backToday.textContent = 'Back to Today';
      backToday.title = 'Return to Today';
      backToday.addEventListener('click', () => setView('today'));
      btns.appendChild(backToday);
    }
    empty.appendChild(btns);
    panel.appendChild(empty);
    return;
  }
  const t = tasks[state.workIndex];
  const card = document.createElement('div');
  card.className = 'work-card';
  const head = document.createElement('div');
  head.className = 'work-head';
  const h = document.createElement('h2');
  h.textContent = t.title;
  head.appendChild(h);

  const meta = document.createElement('div');
  meta.className = 'work-meta';
  const due = dueChip(t);
  if (due) meta.appendChild(due);
  const qspan = document.createElement('span');
  qspan.className = 'meta';
  qspan.textContent = quadrantLabel(t);
  meta.appendChild(qspan);
  if (t.tags.length) meta.appendChild(tagChips(t));
  head.appendChild(meta);

  const subBox = document.createElement('div');
  subBox.className = 'work-subtasks-box';
  const subDone = t.subtasks ? t.subtasks.filter((s) => s.done).length : 0;
  const subHead = document.createElement('h3');
  subHead.textContent =
    t.subtasks && t.subtasks.length
      ? `Steps (${subDone}/${t.subtasks.length})`
      : 'Steps';
  subBox.appendChild(subHead);
  const subWrap = document.createElement('div');
  subWrap.className = 'work-subtasks';
  for (const s of t.subtasks || []) {
    const rowWrap = document.createElement('div');
    rowWrap.className = 'work-subtask-row';
    const label = document.createElement('label');
    label.className = 'work-subtask' + (s.done ? ' done' : '');
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.checked = s.done;
    cb.addEventListener('change', async () => {
      try {
        await api('PATCH', `/api/subtasks/${s.id}`, { done: cb.checked });
        pushUndo('toggle subtask', () =>
          api('PATCH', `/api/subtasks/${s.id}`, { done: s.done })
        );
        track('subtask_toggle');
        await refresh();
      } catch (e) {
        fail(e);
      }
    });
    const span = document.createElement('span');
    span.textContent = s.title;
    label.append(cb, span);
    const moveWrap = document.createElement('span');
    moveWrap.className = 'subtask-move step-move-btns';
    const up = document.createElement('button');
    up.type = 'button';
    up.textContent = '↑';
    up.title = 'Move step up';
    up.addEventListener('click', () => moveSubtaskOrder(t, s, -1));
    const down = document.createElement('button');
    down.type = 'button';
    down.textContent = '↓';
    down.title = 'Move step down';
    down.addEventListener('click', () => moveSubtaskOrder(t, s, 1));
    moveWrap.append(up, down);
    const pull = document.createElement('button');
    pull.type = 'button';
    pull.className = 'step-pull-btn';
    pull.textContent = 'Pull out';
    pull.title = 'Turn this step back into its own task';
    pull.addEventListener('click', () => pullOutSubtask(t, s));
    rowWrap.append(label, moveWrap, pull);
    subWrap.appendChild(rowWrap);
  }
  const stepAdd = document.createElement('div');
  stepAdd.className = 'step-add-row';
  const stepInput = document.createElement('input');
  stepInput.placeholder = 'Add a step… (optional)';
  stepInput.title = 'Add a step to this task';
  const stepBtn = document.createElement('button');
  stepBtn.type = 'button';
  stepBtn.textContent = 'Add step';
  const addStepNow = async () => {
    const title = stepInput.value.trim();
    if (!title) return;
    try {
      await api('POST', `/api/tasks/${t.id}/subtasks`, { title });
      stepInput.value = '';
      await refresh();
    } catch (e) {
      fail(e);
    }
  };
  stepBtn.addEventListener('click', addStepNow);
  stepInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      addStepNow();
    }
  });
  stepAdd.append(stepInput, stepBtn);
  subWrap.appendChild(stepAdd);
  subBox.appendChild(subWrap);
  head.appendChild(subBox);
  card.appendChild(head);

  const timerRow = document.createElement('div');
  timerRow.className = 'work-timer';
  const activeTimer = state.activeTimer;
  if (activeTimer) {
    const lbl = document.createElement('span');
    lbl.textContent =
      activeTimer.task_id === t.id
        ? 'Tracking this task'
        : `Timer running: ${activeTimer.task_title}`;
    const elapsed = document.createElement('span');
    elapsed.className = 'elapsed';
    elapsed.id = 'work-elapsed';
    elapsed.dataset.startedAt = activeTimer.started_at;
    elapsed.textContent = '00:00';
    const stopBtn = document.createElement('button');
    stopBtn.type = 'button';
    stopBtn.textContent = 'Stop timer';
    stopBtn.title = 'Stop the timer and save elapsed time';
    stopBtn.addEventListener('click', stopTimer);
    timerRow.append(lbl, elapsed, stopBtn);
  } else {
    const startBtn = document.createElement('button');
    startBtn.type = 'button';
    startBtn.textContent = 'Start timer';
    startBtn.title = 'Track elapsed time on this task';
    startBtn.addEventListener('click', () => startTimer(t.id));
    timerRow.appendChild(startBtn);
  }
  card.appendChild(timerRow);

  const totals = document.createElement('div');
  totals.id = 'work-time-totals';
  totals.className = 'work-time-totals';
  totals.dataset.taskId = t.id;
  card.appendChild(totals);
  if (!state.timeTotals || state.timeTotals.taskId !== t.id) {
    loadTimeTotals(t.id).then(() => updateTimerDisplay());
  }

  const timeAdd = document.createElement('div');
  timeAdd.className = 'work-time-add';
  const timeLbl = document.createElement('span');
  timeLbl.textContent = 'Log time manually:';
  const minInput = document.createElement('input');
  minInput.type = 'number';
  minInput.min = '0';
  minInput.step = '1';
  minInput.placeholder = 'min';
  minInput.title = 'Minutes to add manually';
  const addTimeBtn = document.createElement('button');
  addTimeBtn.type = 'button';
  addTimeBtn.textContent = 'Add time';
  addTimeBtn.title = 'Add a manual time entry to this task';
  addTimeBtn.addEventListener('click', async () => {
    const mins = Number(minInput.value);
    if (!Number.isFinite(mins) || mins <= 0) {
      toast('Enter minutes first');
      return;
    }
    try {
      await api('POST', `/api/tasks/${t.id}/time`, {
        seconds: Math.round(mins * 60),
      });
      const totals = await api('GET', `/api/time_totals?task_id=${encodeURIComponent(t.id)}`).catch(() => null);
      await refresh();
      toast(
        totals
          ? `Added ${mins}m · Today ${formatDuration(totals.today_seconds)} · This task ${formatDuration(totals.task_seconds)}`
          : `Added ${mins}m`
      );
    } catch (e) {
      fail(e);
    }
  });
  timeAdd.append(timeLbl, minInput, addTimeBtn);
  const timeMore = document.createElement('details');
  timeMore.className = 'work-more';
  const timeSum = document.createElement('summary');
  timeSum.textContent = 'Log time manually';
  timeMore.append(timeSum, timeAdd);
  card.appendChild(timeMore);

  if (t.notes && t.notes.trim()) {
    const notes = document.createElement('div');
    notes.className = 'work-notes';
    notes.textContent = t.notes;
    card.appendChild(notes);
  }

  if (t.work_status) {
    const sb = document.createElement('div');
    sb.className = 'status-banner';
    const st = document.createElement('strong');
    st.textContent = statusLabel(t.work_status);
    const note = document.createElement('span');
    note.textContent = t.status_note ? ` — ${t.status_note}` : '';
    sb.append(st, note);
    if (t.work_status === 'paused') {
      const clear = document.createElement('button');
      clear.type = 'button';
      clear.textContent = 'Resume (Active)';
      clear.title = 'Clear status and return to Active';
      clear.addEventListener('click', () => setStatus(t, '', null));
      sb.appendChild(clear);
    }
    card.appendChild(sb);
  }
  if (state.statusPromptTask !== t.id) {
    state.statusPrompt = null;
  }
  const statusRow = document.createElement('div');
  statusRow.className = 'outcome-chips';
  for (const [val, label] of [
    ['too_big', 'Too big'],
    ['paused', 'Paused'],
    ['dropped', 'Drop / cancel'],
  ]) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'outcome-chip' + (t.work_status === val ? ' selected' : '');
    b.textContent = label;
    b.title = `Set status: ${label}`;
    b.addEventListener('click', () => {
      if (val === 'too_big') {
        setStatus(t, 'too_big', null);
      } else {
        state.statusPrompt = { taskId: t.id, status: val, note: '' };
        state.statusPromptTask = t.id;
        renderWork();
      }
    });
    statusRow.appendChild(b);
  }
  card.appendChild(statusRow);

  if (state.statusPrompt && state.statusPrompt.taskId === t.id) {
    const sp = state.statusPrompt;
    const box = document.createElement('div');
    box.className = 'breakdown-box';
    const lbl = document.createElement('div');
    lbl.className = 'breakdown-title';
    lbl.textContent =
      sp.status === 'paused'
        ? 'Paused — what are you waiting on / blocked by? (required)'
        : 'Dropped / cancelled — reason (optional)';
    const ta = document.createElement('input');
    ta.type = 'text';
    ta.value = sp.note || '';
    ta.placeholder =
      sp.status === 'paused'
        ? 'Pick a suggestion or type a note…'
        : 'Pick a reason or type one…';
    ta.setAttribute(
      'list',
      sp.status === 'paused' ? 'paused-suggestions' : 'dropped-suggestions'
    );
    ta.addEventListener('input', () => {
      state.statusPrompt.note = ta.value;
    });
    const chips = document.createElement('div');
    chips.className = 'suggest-list';
    const suggestions =
      sp.status === 'paused'
        ? [
            'Waiting on someone',
            'Waiting on delivery',
            'Blocked by dependency',
            'Needs a decision',
            'Needs more information',
            'Not now — revisit later',
          ]
        : [
            'Not important now',
            'Too much effort',
            'Duplicate',
            'Superseded',
            'No longer needed',
            'Too expensive',
          ];
    for (const s of suggestions) {
      const chip = document.createElement('button');
      chip.type = 'button';
      chip.textContent = s;
      chip.addEventListener('click', () => {
        ta.value = s;
        state.statusPrompt.note = s;
      });
      chips.appendChild(chip);
    }
    const actions2 = document.createElement('div');
    actions2.className = 'dialog-actions';
    const save = document.createElement('button');
    save.type = 'button';
    save.className = 'primary';
    save.textContent = 'Save status';
    save.addEventListener('click', () => {
      const note = (state.statusPrompt.note || ta.value || '').trim();
      if (sp.status === 'paused' && !note) {
        toast('A short note is required for Paused');
        return;
      }
      setStatus(t, sp.status, note || null);
    });
    const cancel = document.createElement('button');
    cancel.type = 'button';
    cancel.textContent = 'Cancel';
    cancel.addEventListener('click', () => {
      state.statusPrompt = null;
      renderWork();
    });
    actions2.append(save, cancel);
    box.append(lbl, ta, chips, actions2);
    card.appendChild(box);
  }

  if (t.work_status === 'too_big') {
    const breakWrap = document.createElement('div');
    breakWrap.className = 'breakdown-box';
    const bt = document.createElement('div');
    bt.className = 'breakdown-title';
    bt.textContent = 'Too big — break it into steps';
    breakWrap.appendChild(bt);
    const doneBreak = document.createElement('button');
    doneBreak.type = 'button';
    doneBreak.textContent = 'Done breaking down — back to Active';
    doneBreak.title = 'Clear the Too big status; task stays open with its steps';
    doneBreak.addEventListener('click', () => setStatus(t, '', null));
    breakWrap.appendChild(doneBreak);

    const suggestions = suggestSteps(t);
    if (suggestions.length) {
      const sl = document.createElement('div');
      sl.className = 'hint-text';
      sl.textContent = 'Suggested existing tasks (move in as step, removes them from Matrix; Undo restores):';
      breakWrap.appendChild(sl);
      const row = document.createElement('div');
      row.className = 'suggest-list';
      for (const s of suggestions) {
        const b = document.createElement('button');
        b.type = 'button';
        b.textContent = `Move in: ${s.title}`;
        b.title = 'Move this existing task into this task as a step';
        b.addEventListener('click', () => moveExistingAsStep(t, s));
        row.appendChild(b);
      }
      breakWrap.appendChild(row);
    }

    const findRow = document.createElement('div');
    findRow.className = 'step-add-row';
    const findInput = document.createElement('input');
    findInput.placeholder = 'Find existing task to move in…';
    findInput.title = 'Search active tasks';
    const findResults = document.createElement('div');
    findResults.className = 'suggest-list';
    const updateFind = () => {
      findResults.textContent = '';
      const q = findInput.value.trim().toLowerCase();
      if (!q) return;
      const matches = state.tasks
        .filter(
          (x) =>
            x.id !== t.id &&
            !x.completed &&
            !x.is_inbox &&
            x.work_status !== 'dropped' &&
            x.title.toLowerCase().includes(q)
        )
        .slice(0, 6);
      if (!matches.length) {
        const none = document.createElement('div');
        none.className = 'hint-text';
        none.textContent = 'No matching active tasks.';
        findResults.appendChild(none);
        return;
      }
      for (const m of matches) {
        const b = document.createElement('button');
        b.type = 'button';
        b.textContent = `Move in: ${m.title}`;
        b.addEventListener('click', () => moveExistingAsStep(t, m));
        findResults.appendChild(b);
      }
    };
    findInput.addEventListener('input', updateFind);
    findRow.append(findInput);
    breakWrap.append(findRow, findResults);

    const manual = document.createElement('div');
    manual.className = 'step-add-row';
    const mi = document.createElement('input');
    mi.placeholder = 'Add a step… (optional)';
    mi.title = 'Add a step to this task';
    const mb = document.createElement('button');
    mb.type = 'button';
    mb.textContent = 'Add step';
    mb.addEventListener('click', async () => {
      const title = mi.value.trim();
      if (!title) return;
      try {
        await api('POST', `/api/tasks/${t.id}/subtasks`, { title });
        mi.value = '';
        await refresh();
      } catch (e) {
        fail(e);
      }
    });
    manual.append(mi, mb);
    breakWrap.appendChild(manual);
    card.appendChild(breakWrap);
  }

  const actions = document.createElement('div');
  actions.className = 'work-actions';
  const doneBtn = document.createElement('button');
  doneBtn.type = 'button';
  doneBtn.className = 'primary';
  doneBtn.textContent = 'Done';
  if (BUSY_STATUSES.includes(t.work_status)) {
    doneBtn.disabled = true;
    doneBtn.title = `Clear "${statusLabel(t.work_status)}" status before completing`;
  } else {
    doneBtn.title = 'Mark this task complete (d)';
  }
  doneBtn.addEventListener('click', workCompleteCurrent);
  const prevBtn = document.createElement('button');
  prevBtn.type = 'button';
  prevBtn.textContent = 'Prev';
  prevBtn.title = 'Previous task (k)';
  prevBtn.addEventListener('click', () => workSkip(-1));
  const skipBtn = document.createElement('button');
  skipBtn.type = 'button';
  skipBtn.textContent = 'Skip';
  skipBtn.title = 'Show the next task in the queue (s / j)';
  skipBtn.addEventListener('click', () => workSkip(1));
  const editBtn = document.createElement('button');
  editBtn.type = 'button';
  editBtn.textContent = 'Edit';
  editBtn.title = 'Edit notes, subtasks, tags and due date';
  editBtn.addEventListener('click', () => openEditor(t));
  actions.append(doneBtn, prevBtn, skipBtn, moveSelect(t), editBtn);
  card.appendChild(actions);

  const resRow = document.createElement('div');
  resRow.className = 'work-reschedule';
  const mkRes = (label, days) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = label;
    b.title = `Reschedule to ${addDaysStr(days)}`;
    b.addEventListener('click', () => rescheduleTask(t, addDaysStr(days)));
    return b;
  };
  const dueInput = document.createElement('input');
  dueInput.type = 'date';
  dueInput.value = t.due_date || '';
  dueInput.title = 'Pick a new due date';
  const applyBtn = document.createElement('button');
  applyBtn.type = 'button';
  applyBtn.textContent = 'Set due date';
  applyBtn.addEventListener('click', () => rescheduleTask(t, dueInput.value || null));
  resRow.append(mkRes('Tomorrow', 1), mkRes('Next week', 7), dueInput, applyBtn);
  const resMore = document.createElement('details');
  resMore.className = 'work-more';
  const resSum = document.createElement('summary');
  resSum.textContent = 'Reschedule';
  resMore.append(resSum, resRow);
  card.appendChild(resMore);

  const layout = document.createElement('div');
  layout.className = 'work-layout';
  const mainCol = document.createElement('div');
  mainCol.className = 'work-main';
  const sideCol = document.createElement('div');
  sideCol.className = 'work-side';
  mainCol.appendChild(card);

  // Up next list
  const nextWrap = document.createElement('div');
  nextWrap.className = 'work-upnext';
  const nh = document.createElement('h3');
  nh.textContent = `Up next (${Math.max(0, tasks.length - state.workIndex - 1)})`;
  nextWrap.appendChild(nh);
  const list = document.createElement('div');
  list.className = 'work-upnext-list';
  const upcoming = tasks.slice(state.workIndex + 1, state.workIndex + 11);
  if (!upcoming.length) {
    const empty = document.createElement('div');
    empty.className = 'hint-text';
    empty.textContent = 'No more tasks after this one in the queue.';
    nextWrap.appendChild(empty);
  } else {
    upcoming.forEach((ut) => {
      const idx = tasks.indexOf(ut);
      const item = document.createElement('button');
      item.type = 'button';
      item.className = 'work-upnext-item';
      item.title = 'Click to work on this task now';
      const title = document.createElement('span');
      title.className = 'un-title';
      title.textContent = ut.title;
      const meta2 = document.createElement('span');
      meta2.className = 'un-meta';
      const bits = [quadrantLabel(ut)];
      if (ut.due_date) bits.push(ut.due_time ? `${ut.due_date} ${ut.due_time}` : ut.due_date);
      if (ut.tags.length) bits.push(ut.tags.map((g) => `#${g.name}`).join(' '));
      meta2.textContent = bits.join(' · ');
      item.append(title, meta2);
      item.addEventListener('click', () => {
        state.workIndex = idx;
        renderWork();
      });
      list.appendChild(item);
    });
    nextWrap.appendChild(list);
  }
  sideCol.appendChild(nextWrap);
  layout.append(mainCol, sideCol);
  panel.appendChild(layout);
  updateTimerDisplay();
}

function renderCalendar() {
  const month = state.calendarMonth;
  const y = month.getFullYear();
  const m = month.getMonth();
  const title = $('cal-title');
  title.textContent = month.toLocaleDateString(undefined, { month: 'long', year: 'numeric' });
  const grid = $('cal-grid');
  grid.textContent = '';
  for (const d of ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']) {
    const cell = document.createElement('div');
    cell.className = 'cal-dow';
    cell.textContent = d;
    grid.appendChild(cell);
  }
  const today = localDateStr();
  const first = new Date(y, m, 1);
  const offset = (first.getDay() + 6) % 7;
  const start = new Date(y, m, 1 - offset);
  for (let i = 0; i < 42; i++) {
    const d = new Date(start.getFullYear(), start.getMonth(), start.getDate() + i);
    const ds = localDateStr(d);
    const cell = document.createElement('button');
    cell.type = 'button';
    cell.className = 'cal-cell';
    cell.dataset.date = ds;
    if (d.getMonth() !== m) cell.classList.add('other');
    if (ds === today) cell.classList.add('today');
    if (ds === state.calendarSelected) cell.classList.add('selected');
    const dayTasks = state.tasks.filter(
      (t) => !t.is_inbox && t.work_status !== 'dropped' && t.due_date === ds
    );
    const activeCount = dayTasks.filter((t) => !t.completed).length;
    const hasOverdue = dayTasks.some((t) => !t.completed && ds < today);
    const num = document.createElement('span');
    num.className = 'cal-daynum';
    num.textContent = String(d.getDate());
    cell.appendChild(num);
    if (activeCount) {
      const count = document.createElement('span');
      count.className = 'cal-count' + (hasOverdue ? ' overdue' : '');
      count.textContent = String(activeCount);
      cell.appendChild(count);
    }
    cell.addEventListener('click', () => {
      state.calendarSelected = ds;
      renderCalendar();
    });
    grid.appendChild(cell);
  }

  const dayEl = $('cal-day');
  dayEl.textContent = '';
  const selected = state.tasks
    .filter(
      (t) =>
        !t.is_inbox && t.work_status !== 'dropped' && t.due_date === state.calendarSelected
    )
    .sort(
      (a, b) =>
        (a.due_time || '99:99').localeCompare(b.due_time || '99:99') ||
        compareText(a.title, b.title)
    );
  const h = document.createElement('h3');
  h.textContent = `${state.calendarSelected} — ${selected.length} task(s)`;
  dayEl.appendChild(h);
  if (!selected.length) {
    const empty = document.createElement('div');
    empty.className = 'hint-text';
    empty.textContent = 'No tasks due on this day.';
    dayEl.appendChild(empty);
    return;
  }
  for (const t of selected) {
    const row = document.createElement('div');
    row.className = 'cal-task' + (t.completed ? ' completed' : '');
    const time = document.createElement('span');
    time.className = 'ct-time';
    time.textContent = t.due_time || '—';
    const calExpanded = state.inlineEditId === t.id;
    const titleBtn = document.createElement('button');
    titleBtn.type = 'button';
    titleBtn.className = 'ct-title';
    titleBtn.textContent = `${calExpanded ? '▾' : '▸'} ${t.title}`;
    titleBtn.title = 'Click to expand/edit inline';
    titleBtn.setAttribute('aria-expanded', calExpanded ? 'true' : 'false');
    titleBtn.addEventListener('click', () => {
      state.inlineEditId = calExpanded ? null : t.id;
      renderCalendar();
    });
    const done = document.createElement('input');
    done.type = 'checkbox';
    done.checked = t.completed;
    done.title = 'Mark complete';
    done.addEventListener('change', () => toggleComplete(t, done.checked));
    row.append(time, titleBtn, done);
    const due = dueChip(t);
    if (due) row.appendChild(due);
    if (t.tags.length) row.appendChild(tagChips(t));
    if (calExpanded) row.appendChild(buildInlineEditor(t));
    dayEl.appendChild(row);
  }
}

async function saveWeekly(silent = false) {
  const week = state.weekly.week_start || weekStartStr();
  try {
    await api('PUT', `/api/weekly-review/${week}`, state.weekly.state);
    const status = $('weekly-status');
    if (status) status.textContent = 'Saved';
    if (!silent) track('weekly_review');
  } catch (e) {
    fail(e);
  }
}

function renderWeeklyReview() {
  const week = state.weekly.week_start || weekStartStr();
  if (!state.weekly.state.steps) state.weekly.state.steps = {};
  const steps = state.weekly.state.steps;
  $('weekly-review-title').textContent = `Weekly notes — week of ${week}`;
  const wrap = $('weekly-steps');
  wrap.textContent = '';
  for (const [key, label] of WEEKLY_STEPS) {
    const l = document.createElement('label');
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.checked = !!steps[key];
    cb.addEventListener('change', () => {
      state.weekly.state.steps[key] = cb.checked;
      saveWeekly(true);
    });
    l.append(cb, label);
    wrap.appendChild(l);
  }
  const outcomes = $('weekly-outcomes');
  outcomes.value = state.weekly.state.outcomes || '';
  const status = $('weekly-status');
  status.textContent = '';
}

function renderReview() {
  const s = state.stats;
  if (!s) return;
  renderWeeklyReview();
  const warning = $('review-warning');
  warning.textContent = '';
  warning.className = 'review-warning';
  const week = s.weeks[s.weeks.length - 1];
  if (week) {
    if (week.added > week.completed) {
      warning.classList.add('warn');
      warning.textContent = `Backlog grew this week by ${week.net}: added ${week.added}, completed ${week.completed}. Consider dropping or deferring some tasks.`;
    } else if (week.added === 0 && week.completed === 0) {
      warning.textContent = 'No task activity yet this week.';
    } else {
      warning.classList.add('good');
      warning.textContent = `Good — completed ${week.completed} vs added ${week.added} this week.`;
    }
  }

  const cards = $('review-cards');
  cards.textContent = '';
  const net = week ? week.net : 0;
  const uncatCount = state.tasks.filter((t) => !t.completed && isUncategorised(t)).length;
  const items = [
    ['Open', s.open, ''],
    ['Overdue', s.overdue, s.overdue > 0 ? 'bad' : ''],
    ['Due today', s.due_today, s.due_today > 0 ? 'warn' : ''],
    ['Stale >30d', s.stale_open, s.stale_open > 0 ? 'warn' : ''],
    ['Avg open age', `${Math.round(s.avg_open_age_days)}d`, ''],
    ['Added this week', week ? week.added : 0, ''],
    ['Completed this week', week ? week.completed : 0, ''],
    ['Net change', net > 0 ? `+${net}` : `${net}`, net > 0 ? 'warn' : net < 0 ? 'good' : ''],
    ['Time this week', formatDuration(s.time_this_week_seconds), ''],
    ['Avg time per completed', formatDuration(Math.round(s.avg_seconds_per_completed || 0)), ''],
    ['Uncategorised', uncatCount, uncatCount > 0 ? 'warn' : ''],
  ];
  for (const [label, value, cls] of items) {
    const div = document.createElement('div');
    div.className = 'metric' + (cls ? ` ${cls}` : '');
    const l = document.createElement('div');
    l.className = 'm-label';
    l.textContent = label;
    const v = document.createElement('div');
    v.className = 'm-value';
    v.textContent = String(value);
    div.append(l, v);
    cards.appendChild(div);
  }

  const table = $('review-weeks');
  table.textContent = '';
  const thead = document.createElement('thead');
  const hr = document.createElement('tr');
  for (const h of ['Week', 'Added', 'Completed', 'Net']) {
    const th = document.createElement('th');
    th.textContent = h;
    hr.appendChild(th);
  }
  thead.appendChild(hr);
  table.appendChild(thead);
  const tbody = document.createElement('tbody');
  for (const w of s.weeks) {
    const tr = document.createElement('tr');
    const vals = [w.week_start, w.added, w.completed, w.net > 0 ? `+${w.net}` : `${w.net}`];
    vals.forEach((val, i) => {
      const td = document.createElement('td');
      td.textContent = String(val);
      if (i === 3 && w.net > 0) td.className = 'neg';
      if (i === 3 && w.net < 0) td.className = 'pos';
      tr.appendChild(td);
    });
    tbody.appendChild(tr);
  }
  table.appendChild(tbody);

  const quads = $('review-quads');
  quads.textContent = '';
  const qul = document.createElement('ul');
  qul.className = 'review-list';
  for (const q of s.completed_by_quadrant) {
    const li = document.createElement('li');
    const a = document.createElement('span');
    a.textContent = q.label;
    const b = document.createElement('span');
    b.textContent = String(q.count);
    li.append(a, b);
    qul.appendChild(li);
  }
  quads.appendChild(qul);

  const oldest = $('review-oldest');
  oldest.textContent = '';
  if (!s.oldest_open.length) {
    const div = document.createElement('div');
    div.className = 'hint-text';
    div.textContent = 'No open tasks.';
    oldest.appendChild(div);
  } else {
    const ul = document.createElement('ul');
    ul.className = 'review-list';
    for (const t of s.oldest_open) {
      const li = document.createElement('li');
      const a = document.createElement('span');
      a.textContent = t.title;
      const b = document.createElement('span');
      b.textContent = `Added ${String(t.created_at).slice(0, 10)}`;
      li.append(a, b);
      ul.appendChild(li);
    }
    oldest.appendChild(ul);
  }

  const timeEl = $('review-time');
  timeEl.textContent = '';
  if (!s.time_by_category || !s.time_by_category.length) {
    const div = document.createElement('div');
    div.className = 'hint-text';
    div.textContent = 'No tracked time yet — use Start timer in Work.';
    timeEl.appendChild(div);
  } else {
    const ul = document.createElement('ul');
    ul.className = 'review-list';
    for (const t of s.time_by_category) {
      const li = document.createElement('li');
      const a = document.createElement('span');
      a.textContent = t.name;
      const b = document.createElement('span');
      b.textContent = formatDuration(t.seconds);
      li.append(a, b);
      ul.appendChild(li);
    }
    timeEl.appendChild(ul);
  }

  renderReviewExtras();
}

async function renderJoplinConfig() {
  const status = $('joplin-status');
  if (status) status.textContent = '';
  try {
    const cfg = await api('GET', '/api/joplin/config');
    $('joplin-url').value = cfg.url || 'http://127.0.0.1:41184';
    $('joplin-notebook').value = cfg.notebook || 'Tetrad';
    $('joplin-token').value = '';
    $('joplin-token').placeholder = cfg.token_set
      ? 'Token saved — leave blank to keep'
      : 'Paste Web Clipper token';
    $('joplin-clear-token').checked = false;
    if (status) status.textContent = cfg.token_set ? 'Joplin token is saved.' : 'No Joplin token saved yet.';
  } catch (_) {
    if (status) status.textContent = 'Joplin settings unavailable.';
  }
}

async function saveJoplinConfig() {
  const status = $('joplin-status');
  try {
    const body = {
      url: $('joplin-url').value.trim(),
      notebook: $('joplin-notebook').value.trim(),
      clear_token: $('joplin-clear-token').checked,
    };
    const token = $('joplin-token').value.trim();
    if (token) body.token = token;
    const cfg = await api('PUT', '/api/joplin/config', body);
    $('joplin-token').value = '';
    $('joplin-token').placeholder = cfg.token_set
      ? 'Token saved — leave blank to keep'
      : 'Paste Web Clipper token';
    $('joplin-clear-token').checked = false;
    if (status) status.textContent = cfg.token_set ? 'Joplin settings saved.' : 'Saved; no Joplin token set.';
    return true;
  } catch (e) {
    if (status) status.textContent = e.message || String(e);
    fail(e);
    return false;
  }
}

async function testJoplin() {
  const status = $('joplin-status');
  if (!(await saveJoplinConfig())) return;
  if (status) status.textContent = 'Testing connection…';
  try {
    const res = await api('POST', '/api/joplin/test');
    if (status) status.textContent = res.message || 'Connection OK';
  } catch (e) {
    if (status) status.textContent = e.message || String(e);
  }
}

async function renderPhonePairing() {
  const box = $('phone-pairing');
  if (!box) return;
  box.textContent = 'Checking phone access…';
  try {
    const d = await api('GET', '/api/onboarding');
    box.textContent = '';
    if (!d.phone_enabled) {
      const p = document.createElement('p');
      p.className = 'hint-text';
      p.textContent = 'LAN / phone access is off (local-only). To enable it, start Tetrad with --lan (or --bind 0.0.0.0:3000), or open the Mac app with TETRAD_LAN=1. Then reopen Settings to pair a phone.';
      box.appendChild(p);
      return;
    }
    if (!d.qr_svg || !d.base_url) {
      const p = document.createElement('p');
      p.className = 'hint-text';
      p.textContent = 'No LAN address detected on this Mac. Connect to Wi-Fi/Ethernet and reopen Settings.';
      box.appendChild(p);
      return;
    }
    const p = document.createElement('p');
    p.className = 'hint-text';
    p.textContent = '1. Connect your phone to the same Wi-Fi. 2. Scan this code — it signs you in automatically. Codes expire after 5 minutes and work once.';
    box.appendChild(p);
    const qr = document.createElement('div');
    qr.className = 'phone-qr';
    qr.innerHTML = d.qr_svg;
    box.appendChild(qr);
    const url = document.createElement('div');
    url.className = 'phone-url';
    url.textContent = d.base_url;
    box.appendChild(url);
    const tokenLine = document.createElement('div');
    tokenLine.className = 'hint-text';
    tokenLine.textContent = 'Or open the address and enter the access token from ~/.config/tetrad/auth-token.';
    box.appendChild(tokenLine);
  } catch (_) {
    box.textContent = 'Phone pairing unavailable.';
  }
}

function renderSettingsBackups() {
  const bInfo = $('settings-backups-info');
  const bList = $('settings-backups-list');
  if (!bInfo || !bList) return;
  bInfo.textContent = '';
  bList.textContent = '';
  const b = state.backups;
  if (!b) {
    bInfo.textContent = 'Backup status unavailable.';
    return;
  }
  bInfo.textContent = `Automatic: on server start + every ${b.every_hours} hours; newest ${b.keep} kept in ${b.dir}`;
  const files = b.backups || [];
  if (!files.length) {
    const empty = document.createElement('div');
    empty.className = 'hint-text';
    empty.textContent = 'No backups yet — press Back up now.';
    bList.appendChild(empty);
    return;
  }
  files.slice(0, 8).forEach((f, idx) => {
    const row = document.createElement('div');
    row.className = 'backup-row';
    const name = document.createElement('span');
    name.className = 'backup-name';
    name.textContent = f.filename;
    row.appendChild(name);
    if (idx === 0) {
      const tag = document.createElement('span');
      tag.className = 'latest-tag';
      tag.textContent = 'latest';
      row.appendChild(tag);
    }
    const meta = document.createElement('span');
    meta.className = 'backup-meta';
    const kb = f.size >= 1024 * 1024
      ? `${(f.size / (1024 * 1024)).toFixed(1)} MB`
      : `${Math.max(1, Math.round(f.size / 1024))} KB`;
    const when = f.modified
      ? new Date(f.modified * 1000).toLocaleString([], {
          day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit',
        })
      : '';
    meta.textContent = `${when} · ${kb}`;
    row.appendChild(meta);
    bList.appendChild(row);
  });
  if (files.length > 8) {
    const more = document.createElement('div');
    more.className = 'hint-text';
    more.textContent = `…and ${files.length - 8} older backup(s) in the folder.`;
    bList.appendChild(more);
  }
}

function renderWeeklyInsights(s) {
  const body = $('review-insights-body');
  const range = $('review-insights-range');
  if (!body) return;
  body.textContent = '';
  const ins = s.insights_this_week || {};
  const last = s.insights_last_week || {};
  const steps = s.step_insights || {};
  const audit = auditSuggestions();
  const active = s.open || 0;
  const week = s.weeks && s.weeks.length ? s.weeks[s.weeks.length - 1] : null;
  if (range && week) range.textContent = `Week of ${week.week_start}`;

  const statDefs = [
    ['Moves', ins.moved || 0],
    ['Auto-moved', ins.auto_moved || 0],
    ['Rescheduled', ins.rescheduled || 0],
    ['Title edits', ins.retitled || 0],
    ['Category edits', ins.recategorised || 0],
    ['Steps nested', ins.step_nests || 0],
    ['Steps pulled out', ins.step_pull_outs || 0],
    ['Steps reordered', ins.step_reorders || 0],
    ['Completed', ins.completed || 0],
  ];
  const statsRow = document.createElement('div');
  statsRow.className = 'insight-stats';
  for (const [label, value] of statDefs) {
    const chip = document.createElement('span');
    chip.className = 'insight-stat';
    const b = document.createElement('b');
    b.textContent = String(value);
    const lb = document.createElement('span');
    lb.textContent = label;
    chip.append(b, lb);
    statsRow.appendChild(chip);
  }
  body.appendChild(statsRow);

  const bullets = [];
  const movesTop = (s.move_pairs_this_week || [])
    .slice(0, 3)
    .map((p) => `${p.from} → ${p.to}: ${p.count}`)
    .join(', ');
  if (ins.moved || ins.auto_moved) {
    bullets.push(
      `Quadrant changes this week: ${ins.moved || 0} manual move(s), ${ins.auto_moved || 0} auto move(s).${movesTop ? ` Top: ${movesTop}.` : ''}`
    );
  }
  if (ins.rescheduled) {
    bullets.push(
      `Dates: ${ins.rescheduled} reschedule(s) this week — if the same tasks keep slipping, make due dates more realistic or split them.`
    );
  }
  if (ins.retitled || ins.recategorised) {
    bullets.push(
      `Edits: ${ins.retitled || 0} title change(s) and ${ins.recategorised || 0} category change(s) recorded this week.`
    );
  } else {
    bullets.push('Title and category edits are now tracked from this week onward.');
  }
  if (steps.total_steps || steps.too_big) {
    let line = `Steps: ${steps.total_steps || 0} across ${steps.tasks_with_steps || 0} active task(s), ${steps.done_steps || 0} done.`;
    if (steps.too_big_without_steps) {
      line += ` ${steps.too_big_without_steps} Too big task(s) have no steps yet.`;
    }
    if ((steps.max_steps || 0) >= 5) {
      line += ` "${steps.max_steps_task}" has ${steps.max_steps} steps — pull some out if it feels overloaded.`;
    }
    bullets.push(line);
  }
  if (audit.length) {
    const pct = active ? Math.round((audit.length / active) * 100) : 0;
    bullets.push(
      `Categorisation check: ${audit.length} of ${active} active task(s) (${pct}%) disagree with the quadrant rules. Use the Quadrant audit below to apply or ignore suggestions.`
    );
  } else if (active) {
    bullets.push('Categorisation check: every active task matches the current quadrant rules.');
  }
  if ((s.category_counts || []).length) {
    const summary = s.category_counts
      .slice(0, 5)
      .map((c) => `${c.name} ${c.count}`)
      .join(', ');
    bullets.push(`Categories in use: ${summary}.`);
  }
  if (ins.added || ins.completed || last.completed) {
    bullets.push(
      `Flow this week: ${ins.added || 0} added, ${ins.completed || 0} completed (last week: ${last.completed || 0} completed).`
    );
  }
  const list = document.createElement('ul');
  list.className = 'insight-bullets';
  for (const text of bullets) {
    const li = document.createElement('li');
    li.textContent = text;
    list.appendChild(li);
  }
  body.appendChild(list);
}

function renderReviewExtras() {
  const today = localDateStr();
  const s = state.stats || {};
  renderWeeklyInsights(s);
  // Quadrant audit — all active tasks whose quadrant differs from the Eisenhower rules.
  // Kept compact: grouped summary, first few rows, expandable; "Apply all" asks first.
  const auditEl = $('review-audit');
  const summaryEl = $('review-audit-summary');
  const actionsEl = $('review-audit-actions');
  const countEl = $('review-audit-count');
  auditEl.textContent = '';
  summaryEl.textContent = '';
  actionsEl.textContent = '';
  const audit = auditSuggestions();
  countEl.textContent = audit.length ? String(audit.length) : '0';
  if (!audit.length) {
    summaryEl.classList.add('hidden');
    actionsEl.classList.add('hidden');
    const div = document.createElement('div');
    div.className = 'hint-text';
    div.textContent = 'No quadrant mismatches against the current Eisenhower rules.';
    auditEl.appendChild(div);
  } else {
    summaryEl.classList.remove('hidden');
    actionsEl.classList.remove('hidden');
    const groups = new Map();
    for (const a of audit) {
      const from = quadrantLabel(a.t);
      const to = a.q ? a.q.label : '?';
      const key = `${from} → ${to}`;
      if (!groups.has(key)) groups.set(key, { from, to, count: 0 });
      groups.get(key).count += 1;
    }
    for (const g of [...groups.values()].sort((a, b) => b.count - a.count)) {
      const pill = document.createElement('span');
      pill.className = 'audit-group';
      pill.textContent = `${g.from} → ${g.to}: ${g.count}`;
      summaryEl.appendChild(pill);
    }
    const limit = state.auditLimit;
    if (audit.length > 1) {
      const allBtn = document.createElement('button');
      allBtn.type = 'button';
      allBtn.textContent = `Apply all (${audit.length})`;
      allBtn.title = 'Move every mismatched task to its suggested quadrant (asks first)';
      allBtn.addEventListener('click', async () => {
        if (!confirm(`Move all ${audit.length} mismatched tasks to their suggested quadrants?`)) return;
        const originals = audit.map(({ t, sug }) => ({
          id: t.id,
          is_urgent: t.is_urgent,
          is_important: t.is_important,
        }));
        try {
          for (const { t, sug } of audit) {
            await api('PATCH', `/api/tasks/${t.id}`, {
              is_urgent: sug.urgent,
              is_important: sug.important,
            });
          }
          pushUndo('apply quadrant suggestions', async () => {
            for (const o of originals) {
              await api('PATCH', `/api/tasks/${o.id}`, {
                is_urgent: o.is_urgent,
                is_important: o.is_important,
              });
            }
          });
          await refresh();
          toast(`Moved ${audit.length} task(s) to suggested quadrants`);
        } catch (e) {
          fail(e);
        }
      });
      actionsEl.appendChild(allBtn);
    }
    if (audit.length > 5) {
      const toggle = document.createElement('button');
      toggle.type = 'button';
      toggle.textContent =
        limit < audit.length
          ? `Show ${Math.min(20, audit.length - limit)} more`
          : 'Show fewer';
      toggle.title = 'Toggle the full audit suggestion list';
      toggle.addEventListener('click', () => {
        if (state.auditLimit >= audit.length) state.auditLimit = 5;
        else state.auditLimit = Math.min(audit.length, state.auditLimit + 20);
        renderReviewExtras();
      });
      actionsEl.appendChild(toggle);
    }
    for (const { t, sug, q } of audit.slice(0, limit)) {
      const row = document.createElement('div');
      row.className = 'audit-row';
      const title = document.createElement('button');
      title.type = 'button';
      title.className = 'title-link';
      title.textContent = t.title;
      title.title = 'Open this task';
      title.addEventListener('click', () => openEditor(t));
      const meta = document.createElement('span');
      meta.className = 'audit-meta';
      meta.textContent = `${quadrantLabel(t)} → ${q ? q.label : '?'} · ${sug.reason}`;
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.textContent = q ? `Move to ${q.label}` : 'Move';
      btn.title = sug.reason;
      btn.addEventListener('click', async () => {
        try {
          await api('PATCH', `/api/tasks/${t.id}`, {
            is_urgent: sug.urgent,
            is_important: sug.important,
          });
          pushUndo('move task to suggested quadrant', () =>
            api('PATCH', `/api/tasks/${t.id}`, {
              is_urgent: t.is_urgent,
              is_important: t.is_important,
            })
          );
          await refresh();
          toast(`Moved to ${q ? q.label : 'suggested'}`);
        } catch (e) {
          fail(e);
        }
      });
      row.append(title, meta, btn);
      auditEl.appendChild(row);
    }
    if (audit.length > limit) {
      const more = document.createElement('div');
      more.className = 'hint-text';
      more.textContent = `Showing ${limit} of ${audit.length} suggestions.`;
      auditEl.appendChild(more);
    }
  }

  // Uncategorised
  const uncatEl = $('review-uncategorised');
  uncatEl.textContent = '';
  const uncat = state.tasks.filter((t) => !t.completed && isUncategorised(t));
  if (!uncat.length) {
    const div = document.createElement('div');
    div.className = 'hint-text';
    div.textContent = 'All active tasks have a category.';
    uncatEl.appendChild(div);
  } else {
    const ul = document.createElement('ul');
    ul.className = 'review-list';
    for (const t of uncat.slice(0, 10)) {
      const li = document.createElement('li');
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'title-link';
      btn.textContent = t.title;
      btn.title = 'Click to edit and add a category tag';
      btn.addEventListener('click', () => openEditor(t));
      const span = document.createElement('span');
      span.className = 'audit-meta';
      span.textContent = t.due_date || 'no due';
      li.append(btn, span);
      ul.appendChild(li);
    }
    uncatEl.appendChild(ul);
  }

  // Recent time entries
  const entriesEl = $('review-time-entries');
  entriesEl.textContent = '';
  if (!state.timeEntries.length) {
    const div = document.createElement('div');
    div.className = 'hint-text';
    div.textContent = 'No time entries yet.';
    entriesEl.appendChild(div);
  } else {
    for (const e of state.timeEntries) {
      const row = document.createElement('div');
      row.className = 'te-row';
      const title = document.createElement('span');
      title.className = 'te-title';
      title.textContent = e.task_title;
      const meta = document.createElement('span');
      meta.className = 'te-meta';
      meta.textContent = String(e.started_at || '').slice(0, 10);
      const mins = document.createElement('input');
      mins.type = 'number';
      mins.min = '0';
      mins.step = '1';
      mins.value = String(Math.round((e.seconds || 0) / 60));
      mins.title = 'Minutes';
      const save = document.createElement('button');
      save.type = 'button';
      save.textContent = 'Save';
      save.title = 'Save minutes';
      save.addEventListener('click', async () => {
        const val = Number(mins.value);
        if (!Number.isFinite(val) || val < 0) {
          toast('Minutes must be 0 or more');
          return;
        }
        try {
          await api('PATCH', `/api/time_entries/${e.id}`, {
            seconds: Math.round(val * 60),
          });
          await refresh();
          toast('Time updated');
        } catch (err) {
          fail(err);
        }
      });
      const del = document.createElement('button');
      del.type = 'button';
      del.className = 'danger';
      del.textContent = 'Delete';
      del.title = 'Delete this time entry';
      del.addEventListener('click', async () => {
        if (!confirm('Delete this time entry?')) return;
        try {
          await api('DELETE', `/api/time_entries/${e.id}`);
          await refresh();
        } catch (err) {
          fail(err);
        }
      });
      row.append(title, meta, mins, save, del);
      entriesEl.appendChild(row);
    }
  }

  const usageEl = $('review-usage');
  usageEl.textContent = '';
  if (!s.usage_this_week || !s.usage_this_week.length) {
    const div = document.createElement('div');
    div.className = 'hint-text';
    div.textContent = 'No usage recorded this week.';
    usageEl.appendChild(div);
  } else {
    const ul = document.createElement('ul');
    ul.className = 'review-list';
    for (const u of s.usage_this_week) {
      const li = document.createElement('li');
      const a = document.createElement('span');
      a.textContent = u.event.replace(/_/g, ' ');
      const b = document.createElement('span');
      b.textContent = String(u.count);
      li.append(a, b);
      ul.appendChild(li);
    }
    usageEl.appendChild(ul);
  }

  const outcomesEl = $('review-outcomes');
  outcomesEl.textContent = '';
  if (!s.outcomes_this_week || !s.outcomes_this_week.length) {
    const div = document.createElement('div');
    div.className = 'hint-text';
    div.textContent = 'No completion outcomes recorded this week.';
    outcomesEl.appendChild(div);
  } else {
    const ul = document.createElement('ul');
    ul.className = 'review-list';
    for (const o of s.outcomes_this_week) {
      const li = document.createElement('li');
      const a = document.createElement('span');
      a.textContent = o.outcome.replace(/_/g, ' ');
      const b = document.createElement('span');
      b.textContent = String(o.count);
      li.append(a, b);
      ul.appendChild(li);
    }
    outcomesEl.appendChild(ul);
  }

  const statusEl = $('review-status-tasks');
  if (statusEl) {
    statusEl.textContent = '';
    const stTasks = s.status_tasks || [];
    if (!stTasks.length) {
      const div = document.createElement('div');
      div.className = 'hint-text';
      div.textContent = 'No active status notes.';
      statusEl.appendChild(div);
    } else {
      for (const t of stTasks) {
        const row = document.createElement('div');
        row.className = 'audit-row';
        const title = document.createElement('button');
        title.type = 'button';
        title.className = 'title-link';
        title.textContent = t.title;
        title.addEventListener('click', () => {
          const task = state.tasks.find((x) => x.id === t.id);
          if (task) openEditor(task);
        });
        const meta = document.createElement('span');
        meta.className = 'audit-meta';
        meta.textContent = `${statusLabel(t.work_status)}${t.status_note ? ` — ${t.status_note}` : ''}`;
        row.append(title, meta);
        statusEl.appendChild(row);
      }
    }
  }
}

function bindEvents() {
  $('undo-btn').addEventListener('click', undoLast);
  $('view-today').addEventListener('click', () => setView('today'));
  $('capture-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    const input = $('capture-input');
    const title = input.value.trim();
    if (!title) return;
    try {
      await api('POST', '/api/tasks', { title, is_inbox: true });
      input.value = '';
      track('quick_capture');
      await refresh();
      toast('Captured to Inbox');
    } catch (err) {
      fail(err);
    }
  });
  $('today-start-work').addEventListener('click', () => {
    const today = localDateStr();
    const committed = state.tasks
      .filter(
        (t) => !t.completed && !t.is_inbox && t.committed_for && t.committed_for <= today
      )
      .map((t) => t.id);
    if (!committed.length) {
      toast('Commit some tasks first');
      return;
    }
    state.workPicked = committed;
    focusInWork(committed[0], { pickedIds: committed, returnTo: 'today' });
  });
  $('weekly-save').addEventListener('click', async () => {
    const outcomes = $('weekly-outcomes');
    state.weekly.state.outcomes = outcomes.value;
    await saveWeekly(false);
    toast('Weekly plan saved');
  });
  $('weekly-outcomes').addEventListener('change', () => {
    state.weekly.state.outcomes = $('weekly-outcomes').value;
    saveWeekly(true);
  });
  $('edit-completed').addEventListener('change', syncEditorStatusList);
  $('edit-status').addEventListener('change', syncEditorStatusList);
  $('edit-tags').addEventListener('change', updateEditorWhy);
  $('edit-due').addEventListener('change', updateEditorWhy);
  $('edit-quadrant').addEventListener('change', updateEditorWhy);
  $('edit-apply-suggestion').addEventListener('click', () => {
    const q = $('edit-apply-suggestion').dataset.quad;
    if (q) {
      $('edit-quadrant').value = q;
      updateEditorWhy();
    }
  });
  for (const btn of document.querySelectorAll('#mobile-nav button')) {
    btn.addEventListener('click', () => setView(btn.dataset.view));
  }
  $('view-matrix').addEventListener('click', () => setView('matrix'));
  $('view-list').addEventListener('click', () => setView('list'));
  $('view-work').addEventListener('click', () => setView('work'));
  $('view-calendar').addEventListener('click', () => setView('calendar'));
  $('view-review').addEventListener('click', () => setView('review'));
  $('cal-prev').addEventListener('click', () => {
    state.calendarMonth = new Date(
      state.calendarMonth.getFullYear(),
      state.calendarMonth.getMonth() - 1,
      1
    );
    renderCalendar();
  });
  $('cal-next').addEventListener('click', () => {
    state.calendarMonth = new Date(
      state.calendarMonth.getFullYear(),
      state.calendarMonth.getMonth() + 1,
      1
    );
    renderCalendar();
  });
  $('cal-today').addEventListener('click', () => {
    const now = new Date();
    state.calendarMonth = new Date(now.getFullYear(), now.getMonth(), 1);
    state.calendarSelected = localDateStr();
    renderCalendar();
  });
  $('search').addEventListener('input', (e) => {
    state.search = e.target.value;
    render();
  });
  $('tag-filter').addEventListener('change', (e) => {
    state.tagFilter = e.target.value;
    render();
  });
  $('status-filter').addEventListener('change', (e) => {
    state.status = e.target.value;
    render();
  });
  $('sort-by').addEventListener('change', (e) => {
    state.sortBy = e.target.value;
    render();
  });

  const autoSelect = $('auto-move-days');
  const pref = autoMovePref();
  autoSelect.value = String(pref);
  if (autoSelect.value !== String(pref)) autoSelect.value = '0';
  autoSelect.addEventListener('change', async (e) => {
    localStorage.setItem('focusAutoMoveDays', e.target.value);
    await maybeAutoMove();
  });

  for (const panel of document.querySelectorAll('.quadrant')) {
    const urgent = panel.dataset.urgent === '1';
    const important = panel.dataset.important === '1';
    const quick = panel.querySelector('.quick-add');
    quick.addEventListener('keydown', async (e) => {
      if (e.key !== 'Enter') return;
      const title = quick.value.trim();
      if (!title) return;
      try {
        await api('POST', '/api/tasks', {
          title,
          is_urgent: urgent,
          is_important: important,
        });
        quick.value = '';
        await refresh();
      } catch (err) {
        fail(err);
      }
    });
  }

  $('bulk-add').addEventListener('click', () => bulkApply('add'));
  $('bulk-remove').addEventListener('click', () => bulkApply('remove'));
  $('bulk-complete').addEventListener('click', () => bulkPatch({ completed: true }, 'Completed'));
  $('bulk-reopen').addEventListener('click', () => bulkPatch({ completed: false }, 'Reopened'));
  $('bulk-move').addEventListener('change', bulkMove);
  $('bulk-reschedule').addEventListener('click', bulkReschedule);
  $('bulk-work').addEventListener('click', () => {
    if (!state.selected.size) {
      toast('Select some tasks first');
      return;
    }
    const picked = [...state.selected];
    state.workPicked = picked;
    focusInWork(picked[0], { pickedIds: picked, returnTo: 'list' });
  });
  $('logout-btn').addEventListener('click', async () => {
    try {
      await fetch('/logout', {
        method: 'POST',
        headers: { 'X-Requested-With': 'tetrad' },
      });
    } catch (_) {}
    location.href = '/login';
  });

  for (const tab of document.querySelectorAll('#mobile-q-tabs button')) {
    tab.addEventListener('click', () => {
      state.mobileQuadrant = tab.dataset.quadrant;
      render();
    });
  }
  $('work-queue').addEventListener('change', (e) => {
    state.workQueue = e.target.value;
    state.workIndex = 0;
    render();
  });
  $('work-undo').addEventListener('click', workUndo);

  $('confirm-form').addEventListener('submit', (e) => {
    e.preventDefault();
    resolveConfirm(true);
  });
  $('confirm-cancel').addEventListener('click', () => resolveConfirm(false));
  $('confirm-dialog').addEventListener('cancel', (e) => {
    e.preventDefault();
    resolveConfirm(false);
  });
  $('complete-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    await submitCompleteDialog();
  });
  $('complete-cancel').addEventListener('click', () => {
    completingTask = null;
    $('complete-dialog').close();
    refresh();
  });
  $('complete-dialog').addEventListener('cancel', (e) => {
    e.preventDefault();
    completingTask = null;
    $('complete-dialog').close();
    refresh();
  });
  $('edit-work-btn').addEventListener('click', () => {
    const id = state.editingId;
    if (!id) return;
    const from = state.view;
    $('editor').close();
    state.workPicked = [id];
    focusInWork(id, { returnTo: from });
  });
  $('backup-btn').addEventListener('click', async () => {
    const status = $('backup-status');
    try {
      const res = await api('POST', '/api/backup');
      state.backups = await api('GET', '/api/backups').catch(() => state.backups);
      renderSettingsBackups();
      status.textContent = `Saved: ${res.filename}`;
      toast(`Backup saved: ${res.filename}`);
    } catch (e) {
      fail(e);
    }
  });
  $('today-audit-link').addEventListener('click', () => setView('review'));
  $('editor-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    await saveEditor();
  });
  $('edit-cancel').addEventListener('click', () => $('editor').close());
  $('edit-delete').addEventListener('click', deleteEditingTask);
  $('subtask-add').addEventListener('click', addSubtaskFromInput);
  $('subtask-new').addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      addSubtaskFromInput();
    }
  });

  $('settings-btn').addEventListener('click', () => {
    const ss = $('settings-status');
    if (ss) ss.textContent = '';
    renderSettingsBackups();
    renderJoplinConfig();
    renderPhonePairing();
    $('settings-dialog').showModal();
  });
  $('settings-close').addEventListener('click', () => $('settings-dialog').close());
  $('settings-form').addEventListener('submit', (e) => e.preventDefault());
  $('tags-btn').addEventListener('click', () => {
    renderTagRows();
    $('tags-dialog').showModal();
  });
  $('tags-close').addEventListener('click', () => $('tags-dialog').close());
  $('tag-new-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    const input = $('tag-new-name');
    const name = input.value.trim();
    if (!name) {
      toast('Tag name is required');
      return;
    }
    try {
      await api('POST', '/api/tags', { name });
      input.value = '';
      await refresh();
    } catch (err) {
      fail(err);
    }
  });

  $('import-btn').addEventListener('click', openImportDialog);
  document.querySelectorAll('.tab').forEach((t) => {
    t.addEventListener('click', () => switchImportTab(t.dataset.importTab));
  });
  for (const id of ['import-paste', 'import-csv', 'import-quadrant', 'import-tag', 'import-new-tag']) {
    $(id).addEventListener('input', buildImportPreview);
    $(id).addEventListener('change', buildImportPreview);
  }
  $('import-submit').addEventListener('click', submitImport);
  $('import-cancel').addEventListener('click', () => $('import-dialog').close());

  $('sync-joplin-btn').addEventListener('click', syncJoplin);
  $('joplin-save-btn').addEventListener('click', saveJoplinConfig);
  $('joplin-test-btn').addEventListener('click', testJoplin);
  $('help-btn').addEventListener('click', () => $('help-dialog').showModal());
  $('help-close').addEventListener('click', () => $('help-dialog').close());

  document.addEventListener('keydown', (e) => {
    const target = e.target;
    const isTyping =
      target &&
      (target.tagName === 'INPUT' ||
        target.tagName === 'TEXTAREA' ||
        target.tagName === 'SELECT' ||
        target.isContentEditable);
    const dialogOpen = !!document.querySelector('dialog[open]');
    if (dialogOpen) {
      if (
        e.key === 'Enter' &&
        (e.metaKey || e.ctrlKey) &&
        $('editor').open &&
        target &&
        target.tagName !== 'TEXTAREA'
      ) {
        e.preventDefault();
        saveEditor();
      } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey) && $('editor').open) {
        e.preventDefault();
        saveEditor();
      }
      return;
    }
    if (isTyping) return;
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'z') {
      e.preventDefault();
      undoLast();
      return;
    }
    if (e.key === '/') {
      e.preventDefault();
      $('search').focus();
    } else if (e.key === 'c') {
      e.preventDefault();
      if (state.view !== 'today') {
        setView('today');
      }
      $('capture-input').focus();
    } else if (e.key === 'n') {
      e.preventDefault();
      openEditor(null);
    } else if (e.key === '?') {
      e.preventDefault();
      $('help-dialog').showModal();
    } else if (state.view === 'work') {
      if (e.key === 'j') {
        e.preventDefault();
        workSkip(1);
      } else if (e.key === 'k') {
        e.preventDefault();
        workSkip(-1);
      } else if (e.key === 'd') {
        e.preventDefault();
        workCompleteCurrent();
      } else if (e.key === 's') {
        e.preventDefault();
        workSkip(1);
      }
    }
  });
}

async function init() {
  const views = ['today', 'matrix', 'list', 'work', 'calendar', 'review'];
  const hashView = location.hash.replace('#', '');
  if (views.includes(hashView)) {
    state.view = hashView;
  }
  window.addEventListener('hashchange', () => {
    const h = location.hash.replace('#', '');
    if (views.includes(h) && h !== state.view) setView(h);
  });
  bindEvents();
  updateUndoButton();
  setInterval(() => {
    updateDueCountdowns();
    updateTimerDisplay();
  }, 1000);
  setInterval(maybeAutoMove, 300000);
  try {
    await refresh();
    await maybeAutoMove();
  } catch (e) {
    fail(e);
  }
}

document.addEventListener('DOMContentLoaded', init);
