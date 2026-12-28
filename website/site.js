// The demo only moves DOM elements. It never requests clipboard or device access.
const $ = (selector) => document.querySelector(selector);
const all = (selector) => [...document.querySelectorAll(selector)];
const stage = $('.stage');
const demo = $('#demo');
const screens = [$('.laptop .glass'), $('.monitor .glass')];
screens[1].append($('.floating').cloneNode(true));
const finders = all('.finder');
finders[1].tabIndex = -1;
const words = all('[data-zh]').map((el) => [el, el.textContent]);
const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
const language = $('#language');
const navigation = $('#nav-toggle');
let zh = false;
let position = 'both';
let typingTimer;
let pointer;
let suppressClick = false;

function hint() {
  const modes = {
    move:
      position === 'both'
        ? [
            'Drag the window to either screen, or click it to try.',
            '将窗口拖到任一块屏幕，或点击窗口试试。',
          ]
        : position === 'mac'
          ? [
              'Now on Mac. Drag or click to move it to Windows.',
              '窗口已在 Mac 上。拖动或点击，把它移到 Windows。',
            ]
          : [
              'Now on Windows. Drag or click to bring it back to Mac.',
              '窗口已在 Windows 上。拖动或点击，把它移回 Mac。',
            ],
    input: [
      'Click the Windows keyboard to type a sample on Mac.',
      '点击 Windows 键盘，在 Mac 上输入示例文字。',
    ],
    copy: $('#copy-demo').classList.contains('pasted')
      ? [
          'Pasted on Windows. Your own clipboard stays untouched.',
          '图片已粘贴到 Windows。演示不会读取你的剪贴板。',
        ]
      : !$('#paste').disabled
        ? ['Copied. Click Paste on the right.', '已复制。点击右边的「粘贴」。']
        : ['Try Copy on the Mac, then Paste on Windows.', '先在 Mac 上复制图片，再到 Windows 上粘贴。'],
  };
  $('#demo-hint').textContent = modes[demo.dataset.mode][zh ? 1 : 0];
}

function closeMenus() {
  $('#langs').hidden = true;
  $('#links').classList.remove('open');
  [language, navigation].forEach((el) => el.setAttribute('aria-expanded', false));
}
function toggleMenu(button, open) {
  closeMenus();
  if (!open) return;
  button.setAttribute('aria-expanded', true);
  if (button === language) $('#langs').hidden = false;
  else $('#links').classList.add('open');
}
language.onclick = () => toggleMenu(language, $('#langs').hidden);
navigation.onclick = () => toggleMenu(navigation, !$('#links').classList.contains('open'));
document.addEventListener('click', (e) => {
  if (!e.target.closest('.locale, #nav-toggle')) closeMenus();
});
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Escape') return;
  if (!$('#langs').hidden) language.focus();
  if ($('#links').classList.contains('open')) navigation.focus();
  closeMenus();
});

function applyLanguage(code) {
  zh = code === 'zh';
  document.documentElement.lang = zh ? 'zh-Hans' : 'en';
  document.title = zh
    ? 'Macdows — 在 Windows 和 Mac 之间双向拖动窗口'
    : 'Macdows — Drag windows between Windows and macOS';
  for (const [el, english] of words) el.textContent = zh ? el.dataset.zh : english;
  for (const el of all('[data-lang]')) el.setAttribute('aria-pressed', el.dataset.lang === code);
  const guide = zh ? 'README.zh-CN.md#配对使用' : 'README.md#pair-the-computers';
  $('[data-guide]').href = 'https://github.com/Dryzk/macdows/blob/main/' + guide;
  for (const finder of finders)
    finder.setAttribute(
      'aria-label',
      zh ? '拖动窗口或按左右方向键跨屏' : 'Drag the window or press an arrow key to switch screens',
    );
  $('#keyboard').setAttribute(
    'aria-label',
    zh ? '从 Windows 键盘输入示例文字' : 'Type a sample from the Windows keyboard',
  );
  navigation.setAttribute('aria-label', zh ? '菜单' : 'Menu');
  if (demo.dataset.mode === 'input') sample();
  hint();
}
all('[data-lang]').forEach(
  (button) =>
    (button.onclick = () => {
      const code = button.dataset.lang;
      try {
        localStorage.setItem('macdows.lang', code);
      } catch {}
      const url = new URL(location.href);
      url.searchParams.set('lang', code);
      history.replaceState(null, '', url);
      applyLanguage(code);
      closeMenus();
      language.focus();
    }),
);
function preferredLanguage() {
  const query = new URLSearchParams(location.search).get('lang');
  if (['en', 'zh'].includes(query)) return query;
  try {
    const saved = localStorage.getItem('macdows.lang');
    if (['en', 'zh'].includes(saved)) return saved;
  } catch {}
  return navigator.language.toLowerCase().startsWith('zh') ? 'zh' : 'en';
}

// Both screens render the same window. Map the two inner edges to x = 0
// so that no pixels of the shared desktop disappear behind the bezels.
function updateScreenGeometry() {
  const box = stage.getBoundingClientRect();
  for (const screen of screens) {
    const rect = screen.getBoundingClientRect();
    screen.style.setProperty('--center', box.top + box.height * 0.45 - rect.top + 'px');
  }
}
updateScreenGeometry();
new ResizeObserver(updateScreenGeometry).observe(stage);

function place(destination) {
  position = destination;
  stage.classList.remove('dragging');
  stage.classList.toggle('settled', destination !== 'both');
  if (destination === 'both') {
    stage.style.removeProperty('--offset');
    stage.style.removeProperty('--dy');
  } else {
    const left = destination === 'mac';
    stage.style.setProperty('--offset', left ? '-21.1cqw' : '21.6cqw');
    stage.style.setProperty('--dy', left ? '0.65cqw' : '-1.4cqw');
  }
  const next = finders[destination === 'windows' ? 1 : 0];
  const focused = finders.includes(document.activeElement);
  for (const button of finders) button.tabIndex = button === next ? 0 : -1;
  if (focused && !pointer) next.focus({ preventScroll: true });
  hint();
}

function desktopX(clientX, left, right) {
  if (clientX < left) return clientX - left;
  if (clientX > right) return clientX - right;
  return 0;
}

for (const finder of finders) {
  finder.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || !e.isPrimary || pointer) return;
    suppressClick = false;
    const rect = finder.getBoundingClientRect();
    const left = screens[0].getBoundingClientRect().right;
    const right = screens[1].getBoundingClientRect().left;
    pointer = {
      id: e.pointerId,
      start: e.clientX,
      left,
      right,
      offset: e.clientX - rect.left - rect.width / 2,
      top: e.clientY - rect.top - rect.height / 2,
      box: stage.getBoundingClientRect(),
    };
    finder.setPointerCapture(e.pointerId);
  });
  finder.addEventListener('pointermove', (e) => {
    if (pointer?.id !== e.pointerId) return;
    if (!suppressClick && Math.abs(e.clientX - pointer.start) < 4) return;
    suppressClick = true;
    stage.classList.add('dragging');
    const { box, offset, top, left, right } = pointer;
    const x = ((desktopX(e.clientX, left, right) - offset) * 100) / box.width;
    const y = ((e.clientY - box.top - top - box.height * 0.45) * 100) / box.width;
    stage.style.setProperty('--offset', Math.min(21.8, Math.max(-21.2, x)) + 'cqw');
    stage.style.setProperty('--dy', Math.min(2.5, Math.max(-2.4, y)) + 'cqw');
  });
  finder.addEventListener('pointerup', (e) => {
    if (pointer?.id !== e.pointerId) return;
    pointer = null;
    if (suppressClick)
      place(parseFloat(stage.style.getPropertyValue('--offset')) >= 0 ? 'windows' : 'mac');
  });
  finder.addEventListener('lostpointercapture', (e) => {
    if (pointer?.id !== e.pointerId) return;
    pointer = null;
    place(position);
  });
  finder.addEventListener('click', (e) => {
    if (!suppressClick || !e.detail) place(position === 'windows' ? 'mac' : 'windows');
    suppressClick = false;
  });
  finder.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      place(e.key === 'ArrowLeft' ? 'mac' : 'windows');
    }
  });
}

for (const row of all('.keyrow:not(:last-child)')) {
  const keys = row.textContent.split(' ').map((ch) => {
    const key = document.createElement('i');
    key.textContent = ch;
    return key;
  });
  row.replaceChildren(...keys);
}
function sample() {
  clearInterval(typingTimer);
  const output = $('#typing-output');
  const keys = all('.keyrow i');
  const text = zh ? '你好，Macdows！' : 'Hello, Macdows!';
  const strokes = zh ? 'nihao macdows' : text.toLowerCase();
  keys.forEach((k) => k.classList.remove('lit'));
  output.textContent = reducedMotion.matches ? text : '';
  if (reducedMotion.matches) return;
  let i = 0;
  typingTimer = setInterval(() => {
    keys.forEach((k) => k.classList.toggle('lit', strokes[i] === (k.textContent || ' ').toLowerCase()));
    output.textContent = text.slice(0, Math.ceil((++i * text.length) / strokes.length));
    if (i > strokes.length) clearInterval(typingTimer);
  }, 110);
}
$('#keyboard').onclick = sample;

function resetPaste() {
  $('#paste').disabled = true;
  $('#copy-demo').classList.remove('pasted');
}
$('#copy').onclick = () => {
  resetPaste();
  $('#paste').disabled = false;
  hint();
};
$('#paste').onclick = () => {
  $('#copy-demo').classList.add('pasted');
  $('#paste').disabled = true;
  hint();
};
for (const button of all('[data-demo]')) {
  button.onclick = () => {
    const mode = button.dataset.demo;
    const replay = mode === demo.dataset.mode;
    demo.dataset.mode = mode;
    for (const item of all('[data-demo]')) item.setAttribute('aria-pressed', button === item);
    for (const layer of all('.floating')) layer.hidden = mode !== 'move';
    $('#input-demo').hidden = mode !== 'input';
    $('#copy-demo').hidden = mode !== 'copy';
    clearInterval(typingTimer);
    if (mode === 'input') sample();
    if (mode === 'copy') resetPaste();
    if (mode === 'move') place(replay ? (position === 'windows' ? 'mac' : 'windows') : 'both');
    hint();
  };
}
for (const button of all('[data-side]')) {
  button.onclick = () => {
    $('.layout').dataset.layout = button.dataset.side;
    for (const item of all('[data-side]')) item.setAttribute('aria-pressed', button === item);
  };
}

// Keep both installers visible, but lead with the one for this computer.
if (/^Mac/.test(navigator.platform) && navigator.maxTouchPoints < 2) {
  for (const group of all('.downloads')) group.prepend(group.querySelector('.mac'));
}

applyLanguage(preferredLanguage());
