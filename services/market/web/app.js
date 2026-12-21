const app = document.getElementById('app');
const path = window.location.pathname.replace(/\/+$/, '') || '/';

const PLATFORM_OPTIONS = [
  'windows-x64',
  'windows-arm64',
  'linux-x64',
  'linux-arm64',
  'macos-x64',
  'macos-arm64',
];

const state = {
  kind: '',
  query: '',
  nextCursor: null,
};

function h(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs)) {
    if (value === undefined || value === null || value === false) continue;
    if (key === 'class') node.className = value;
    else if (key === 'text') node.textContent = value;
    else if (key === 'dataset') Object.assign(node.dataset, value);
    else if (key.startsWith('on') && typeof value === 'function') {
      node.addEventListener(key.slice(2).toLowerCase(), value);
    } else if (key in node) {
      node[key] = value;
    } else {
      node.setAttribute(key, value);
    }
  }
  for (const child of children.flat(Infinity)) {
    if (child === undefined || child === null || child === false) continue;
    node.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return node;
}

function option(value, label) {
  return h('option', { value }, label);
}

async function apiRequest(url, options = {}) {
  const response = await fetch(url, options);
  const text = await response.text();
  let data = null;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = null;
    }
  }
  if (!response.ok) {
    const message = data?.error?.message || `请求失败（HTTP ${response.status}）`;
    throw new Error(message);
  }
  return data;
}

function authHeader(token) {
  return { Authorization: `Bearer ${token}` };
}

function kindLabel(kind) {
  return { theme: '主题', scene: '场景', driver: '驱动插件' }[kind] || kind;
}

function statusLabel(status) {
  return {
    pending: '待审核',
    approved: '已通过',
    rejected: '已拒绝',
    withdrawn: '已撤回',
  }[status] || status;
}

function statusBadge(status) {
  return h('span', { class: `badge ${status}`, text: statusLabel(status) });
}

function platformLabel(platform) {
  return platform === 'any' ? '任意平台' : platform;
}

function formatDate(value) {
  if (!value) return '—';
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString('zh-CN', { hour12: false });
}

function formatBytes(value) {
  if (!Number.isFinite(value)) return '—';
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  return `${(value / 1024 / 1024).toFixed(1)} MB`;
}

function setStatus(node, text, kind = '') {
  node.textContent = text;
  node.className = kind ? `status ${kind}` : 'status';
}

function renderNav() {
  for (const link of document.querySelectorAll('[data-nav]')) {
    const target = link.getAttribute('href');
    const active = target === path;
    link.classList.toggle('active', active);
    if (active) link.setAttribute('aria-current', 'page');
    else link.removeAttribute('aria-current');
  }
}

function renderResourceCard(item) {
  const placeholder = h('div', { class: 'card-art placeholder', text: kindLabel(item.kind) });
  let art = placeholder;
  if (item.previewKey) {
    const img = h('img', {
      class: 'card-art',
      src: `/v1/market/previews/${encodeURIComponent(item.previewKey)}`,
      alt: `${item.name} 预览`,
      loading: 'lazy',
    });
    img.addEventListener('error', () => img.replaceWith(placeholder));
    art = img;
  }
  const badges = [
    h('span', { class: 'badge', text: kindLabel(item.kind) }),
    h('span', { class: 'badge subtle', text: `v${item.version}` }),
  ];
  if (item.platforms?.length) {
    badges.push(
      h('span', {
        class: 'badge subtle',
        text: item.platforms.map(platformLabel).join(' / '),
      }),
    );
  }
  const actions = [
    h(
      'a',
      {
        class: 'button',
        href: `/v1/market/resources/${encodeURIComponent(item.kind)}/${encodeURIComponent(item.id)}/${encodeURIComponent(item.version)}/download`,
        download: `${item.id}-${item.version}.zip`,
      },
      '下载 ZIP',
    ),
  ];
  if (item.sourceUrl) {
    actions.push(
      h(
        'a',
        {
          class: 'link',
          href: item.sourceUrl,
          target: '_blank',
          rel: 'noopener noreferrer',
        },
        '项目主页',
      ),
    );
  }
  return h(
    'article',
    { class: 'resource-card' },
    art,
    h(
      'div',
      { class: 'card-body' },
      h('div', { class: 'badges' }, ...badges),
      h('h2', { text: item.name }),
      h('p', { class: 'publisher', text: `发布者：${item.publisher}` }),
      h('p', { class: 'description', text: item.description || '（无描述）' }),
      item.compatible === false
        ? h('p', {
            class: 'notice warn',
            text: `当前不可用：${item.reason || '与客户端不兼容'}`,
          })
        : null,
      h('p', { class: 'checksum', text: `SHA-256 ${item.sha256}` }),
      h('p', {
        class: 'muted small',
        text: `${formatBytes(item.packageSize)} · 发布于 ${formatDate(item.publishedAt)}`,
      }),
      h('div', { class: 'card-actions' }, ...actions),
    ),
  );
}

function renderBrowse() {
  document.title = 'G-Master 社区市场';
  app.replaceChildren();
  const status = h('p', { class: 'status', role: 'status', 'aria-live': 'polite' });
  const search = h('input', {
    type: 'search',
    placeholder: '搜索名称、描述、发布者',
    value: state.query,
    'aria-label': '搜索资源',
  });
  const kindSelect = h(
    'select',
    { 'aria-label': '资源类型' },
    option('', '全部'),
    option('theme', '主题'),
    option('scene', '场景'),
    option('driver', '驱动插件'),
  );
  kindSelect.value = state.kind;
  const form = h(
    'form',
    {
      class: 'toolbar',
      onSubmit: (event) => {
        event.preventDefault();
        state.query = search.value.trim();
        state.kind = kindSelect.value;
        load(true);
      },
    },
    search,
    kindSelect,
    h('button', { type: 'submit', class: 'button' }, '搜索'),
  );
  const list = h('div', { class: 'resource-grid' });
  const more = h('div', { class: 'more' });
  const moreButton = h(
    'button',
    { type: 'button', class: 'button secondary', onClick: () => load(false) },
    '加载更多',
  );
  more.append(moreButton);
  more.hidden = true;
  kindSelect.addEventListener('change', () => {
    state.kind = kindSelect.value;
    load(true);
  });
  app.append(
    h(
      'div',
      { class: 'page-head' },
      h('h1', { text: '社区市场' }),
      h('p', {
        class: 'muted',
        text: '浏览已发布的主题、场景与驱动插件。安装与更新在 G-Master 桌面端完成。',
      }),
    ),
    form,
    status,
    list,
    more,
  );

  let requestId = 0;
  async function load(reset) {
    const id = ++requestId;
    if (reset) {
      state.nextCursor = null;
      list.replaceChildren(h('p', { class: 'empty', text: '加载中…' }));
      more.hidden = true;
    } else {
      moreButton.disabled = true;
    }
    setStatus(status, '');
    try {
      const params = new URLSearchParams({ limit: '24', apiVersion: '1' });
      if (state.kind) params.set('kind', state.kind);
      if (state.query) params.set('q', state.query);
      if (!reset && state.nextCursor) params.set('cursor', state.nextCursor);
      const data = await apiRequest(`/v1/market/resources?${params.toString()}`);
      if (id !== requestId) return;
      if (reset) list.replaceChildren();
      if (data.items.length === 0 && reset) {
        list.append(h('p', { class: 'empty', text: '没有找到符合条件的资源。' }));
      }
      for (const item of data.items) list.append(renderResourceCard(item));
      state.nextCursor = data.nextCursor || null;
      more.hidden = !state.nextCursor;
    } catch (error) {
      if (id !== requestId) return;
      setStatus(status, `加载失败：${error.message}`, 'error');
      if (reset) list.replaceChildren();
    } finally {
      if (id === requestId) moreButton.disabled = false;
    }
  }
  load(true);
}

function renderSubmit() {
  document.title = '投稿 · G-Master 社区市场';
  app.replaceChildren();
  const status = h('p', { class: 'status', role: 'status', 'aria-live': 'polite' });
  const tokenInput = h('input', {
    type: 'password',
    name: 'token',
    placeholder: 'gm_pub_…',
    autocomplete: 'off',
    required: true,
  });
  const fileInput = h('input', {
    type: 'file',
    name: 'package',
    accept: '.zip,application/zip',
    required: true,
  });
  const checkboxes = PLATFORM_OPTIONS.map((platform) =>
    h('label', {}, h('input', { type: 'checkbox', value: platform }), platform),
  );
  const sourceInput = h('input', {
    type: 'url',
    name: 'sourceUrl',
    placeholder: 'https://github.com/…',
  });
  const licenseInput = h('input', {
    type: 'text',
    name: 'license',
    placeholder: 'MIT / GPL-3.0-or-later / 其他',
  });
  const changelogInput = h('textarea', {
    name: 'changelog',
    rows: 4,
    maxLength: 500,
    placeholder: '这一版改了什么（可选）',
  });
  const submitButton = h('button', { type: 'submit', class: 'button' }, '上传并提交');
  const form = h(
    'form',
    {
      class: 'panel form',
      onSubmit: async (event) => {
        event.preventDefault();
        const token = tokenInput.value.trim();
        if (!token) {
          setStatus(status, '请填写发布者令牌', 'error');
          return;
        }
        const file = fileInput.files?.[0];
        if (!file) {
          setStatus(status, '请选择 ZIP 包', 'error');
          return;
        }
        const params = new URLSearchParams();
        const platforms = checkboxes
          .map((label) => label.querySelector('input'))
          .filter((input) => input.checked)
          .map((input) => input.value);
        if (platforms.length) params.set('platforms', platforms.join(','));
        if (sourceInput.value.trim()) params.set('sourceUrl', sourceInput.value.trim());
        if (licenseInput.value.trim()) params.set('license', licenseInput.value.trim());
        if (changelogInput.value.trim()) params.set('changelog', changelogInput.value.trim());
        submitButton.disabled = true;
        setStatus(status, '上传并校验中…');
        try {
          const data = await apiRequest(`/v1/market/submissions?${params.toString()}`, {
            method: 'POST',
            headers: {
              ...authHeader(token),
              'Content-Type': 'application/zip',
            },
            body: file,
          });
          setStatus(
            status,
            `已提交，编号 ${data.id}，当前状态：待审核。`,
            'success',
          );
          fileInput.value = '';
          await loadMySubmissions();
        } catch (error) {
          setStatus(status, `提交失败：${error.message}`, 'error');
        } finally {
          submitButton.disabled = false;
        }
      },
    },
    h(
      'h2',
      { text: '提交插件' },
    ),
    h(
      'p',
      { class: 'muted' },
      'ZIP 根目录（或唯一顶层目录）内放 plugin.toml。主题/场景只允许清单、说明/许可证/更新日志与 preview.*；驱动必须包含清单中的 executable。',
    ),
    h(
      'label',
      { class: 'field' },
      h('span', {}, '发布者令牌', h('span', { class: 'hint', text: '（由管理员创建，只显示一次）' })),
      tokenInput,
    ),
    h('label', { class: 'field' }, h('span', { text: '插件包（ZIP）' }), fileInput),
    h(
      'fieldset',
      {},
      h('legend', { text: '适用平台' }),
      h(
        'p',
        {
          class: 'muted small',
          text: '驱动必须选择具体平台；主题/场景不选则默认任意平台。',
        },
      ),
      h('div', { class: 'checks' }, ...checkboxes),
    ),
    h(
      'div',
      { class: 'field-row' },
      h('label', { class: 'field' }, h('span', { text: '项目主页（可选）' }), sourceInput),
      h('label', { class: 'field' }, h('span', { text: '许可证（可选）' }), licenseInput),
    ),
    h('label', { class: 'field' }, h('span', { text: '更新日志（可选）' }), changelogInput),
    h('div', { class: 'card-actions' }, submitButton),
  );

  const myStatus = h('p', { class: 'status', role: 'status', 'aria-live': 'polite' });
  const myList = h('div', { class: 'submission-list' });
  const refreshButton = h(
    'button',
    { type: 'button', class: 'button secondary', onClick: () => loadMySubmissions() },
    '刷新我的投稿',
  );

  function renderMySubmission(item, token) {
    const actions = [];
    if (item.status === 'pending') {
      actions.push(
        h(
          'button',
          {
            type: 'button',
            class: 'button secondary',
            onClick: async () => {
              if (!window.confirm('确认撤回这条待审核投稿？')) return;
              try {
                await apiRequest(`/v1/market/submissions/${encodeURIComponent(item.id)}/withdraw`, {
                  method: 'POST',
                  headers: authHeader(token),
                });
                await loadMySubmissions();
              } catch (error) {
                setStatus(myStatus, `撤回失败：${error.message}`, 'error');
              }
            },
          },
          '撤回',
        ),
      );
    }
    return h(
      'article',
      { class: 'submission' },
      h(
        'div',
        { class: 'submission-head' },
        statusBadge(item.status),
        h('h3', { text: `${item.pluginId} v${item.version}` }),
        h('span', { class: 'badge subtle', text: kindLabel(item.kind) }),
      ),
      h('p', { text: item.name }),
      h('p', {
        class: 'muted small',
        text: `投稿编号 ${item.id} · 提交于 ${formatDate(item.submittedAt)}`,
      }),
      item.statusNote
        ? h('p', { class: 'notice warn', text: `备注：${item.statusNote}` })
        : null,
      actions.length ? h('div', { class: 'submission-actions' }, ...actions) : null,
    );
  }

  async function loadMySubmissions() {
    const token = tokenInput.value.trim();
    myList.replaceChildren();
    setStatus(myStatus, '');
    if (!token) {
      setStatus(myStatus, '填写令牌后可查看自己的投稿。');
      return;
    }
    try {
      const data = await apiRequest('/v1/market/submissions?limit=20', {
        headers: authHeader(token),
      });
      if (data.items.length === 0) {
        myList.append(h('p', { class: 'muted', text: '还没有投稿。' }));
        return;
      }
      for (const item of data.items) myList.append(renderMySubmission(item, token));
    } catch (error) {
      setStatus(myStatus, `加载投稿失败：${error.message}`, 'error');
    }
  }

  app.append(
    h(
      'div',
      { class: 'page-head' },
      h('h1', { text: '投稿插件' }),
      h('p', {
        class: 'muted',
        text: '提交后进入待审核队列。管理员会检查清单、文件内容与来源，通过后才会出现在市场目录里。',
      }),
    ),
    form,
    status,
    h(
      'section',
      { class: 'panel' },
      h('div', { class: 'card-actions' }, h('h2', { text: '我的投稿' }), refreshButton),
      myStatus,
      myList,
    ),
  );
}

function renderAdmin() {
  document.title = '管理 · G-Master 社区市场';
  app.replaceChildren();
  const tokenInput = h('input', {
    type: 'password',
    name: 'adminToken',
    placeholder: '管理员令牌',
    autocomplete: 'off',
  });
  const connectButton = h('button', { type: 'button', class: 'button' }, '连接');
  const status = h('p', { class: 'status', role: 'status', 'aria-live': 'polite' });
  const pendingList = h('div', { class: 'submission-list' });
  const publisherList = h('div', { class: 'submission-list' });
  const publisherTokenBox = h('div', { class: 'token-box', hidden: true });
  const publisherName = h('input', {
    type: 'text',
    placeholder: '发布者名称',
    'aria-label': '新发布者名称',
  });
  const createPublisherButton = h(
    'button',
    { type: 'button', class: 'button', onClick: () => createPublisher() },
    '创建发布者',
  );
  let adminToken = '';
  const previewUrls = [];

  function auth() {
    return authHeader(adminToken);
  }

  async function loadPreview(img, submission) {
    try {
      const response = await fetch(
        `/v1/market/admin/submissions/${encodeURIComponent(submission.id)}/preview`,
        { headers: auth() },
      );
      if (!response.ok) return;
      const blob = await response.blob();
      const objectUrl = URL.createObjectURL(blob);
      previewUrls.push(objectUrl);
      img.src = objectUrl;
      img.hidden = false;
    } catch {
      // 预览加载失败不阻塞审核；管理员仍可下载包检查。
    }
  }

  async function downloadPackage(submission) {
    try {
      const response = await fetch(
        `/v1/market/admin/submissions/${encodeURIComponent(submission.id)}/package`,
        { headers: auth() },
      );
      if (!response.ok) throw new Error(`下载失败（HTTP ${response.status}）`);
      const blob = await response.blob();
      const objectUrl = URL.createObjectURL(blob);
      const link = h('a', {
        href: objectUrl,
        download: `${submission.pluginId}-${submission.version}.zip`,
      });
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(objectUrl), 1000);
    } catch (error) {
      setStatus(status, `下载失败：${error.message}`, 'error');
    }
  }

  function renderPending(items) {
    for (const url of previewUrls.splice(0)) URL.revokeObjectURL(url);
    pendingList.replaceChildren();
    if (items.length === 0) {
      pendingList.append(h('p', { class: 'muted', text: '没有待审核投稿。' }));
      return;
    }
    for (const item of items) {
      const noteInput = h('input', {
        type: 'text',
        placeholder: '审核备注 / 拒绝原因',
        'aria-label': `投稿 ${item.id} 的审核备注`,
      });
      const preview = h('img', {
        class: 'preview-img',
        alt: `${item.name} 预览`,
        hidden: true,
      });
      if (item.previewKey) loadPreview(preview, item);
      const actions = [
        h(
          'button',
          {
            type: 'button',
            class: 'button',
            onClick: () => review(item, noteInput.value, true),
          },
          '通过',
        ),
        h(
          'button',
          {
            type: 'button',
            class: 'button danger',
            onClick: () => review(item, noteInput.value, false),
          },
          '拒绝',
        ),
        h(
          'button',
          {
            type: 'button',
            class: 'button secondary',
            onClick: () => downloadPackage(item),
          },
          '下载检查',
        ),
      ];
      pendingList.append(
        h(
          'article',
          { class: 'submission' },
          h(
            'div',
            { class: 'submission-head' },
            statusBadge(item.status),
            h('h3', { text: `${item.pluginId} v${item.version}` }),
            h('span', { class: 'badge subtle', text: kindLabel(item.kind) }),
          ),
          h('p', { text: `${item.name} · 发布者：${item.publisher}` }),
          h('p', {
            class: 'muted small',
            text: `投稿编号 ${item.id} · 提交于 ${formatDate(item.submittedAt)} · ${formatBytes(item.packageSize)} · ${item.platforms.map(platformLabel).join(' / ')}`,
          }),
          h('p', { text: item.description || '（无描述）' }),
          item.sourceUrl
            ? h(
                'p',
                { class: 'small' },
                '来源：',
                h('a', { href: item.sourceUrl, target: '_blank', rel: 'noopener noreferrer' }, item.sourceUrl),
              )
            : null,
          item.license ? h('p', { class: 'small', text: `许可证：${item.license}` }) : null,
          item.changelog
            ? h('p', { class: 'small', text: `更新日志：${item.changelog}` })
            : null,
          h('p', { class: 'checksum', text: `SHA-256 ${item.sha256}` }),
          preview,
          h('div', { class: 'submission-actions' }, noteInput, ...actions),
        ),
      );
    }
  }

  async function review(item, note, approve) {
    const text = note.trim();
    if (!approve && !text) {
      setStatus(status, '拒绝投稿必须填写原因。', 'error');
      return;
    }
    try {
      if (approve) {
        await apiRequest(
          `/v1/market/admin/submissions/${encodeURIComponent(item.id)}/approve`,
          {
            method: 'POST',
            headers: { ...auth(), 'Content-Type': 'application/json' },
            body: JSON.stringify({ note: text || null }),
          },
        );
        setStatus(status, `已通过 ${item.pluginId} v${item.version}。`, 'success');
      } else {
        await apiRequest(`/v1/market/admin/submissions/${encodeURIComponent(item.id)}/reject`, {
          method: 'POST',
          headers: { ...auth(), 'Content-Type': 'application/json' },
          body: JSON.stringify({ reason: text }),
        });
        setStatus(status, `已拒绝 ${item.pluginId} v${item.version}。`, 'success');
      }
      await refreshPending();
    } catch (error) {
      setStatus(status, `审核失败：${error.message}`, 'error');
    }
  }

  function renderPublishers(items) {
    publisherList.replaceChildren();
    if (items.length === 0) {
      publisherList.append(h('p', { class: 'muted', text: '还没有发布者。' }));
      return;
    }
    for (const item of items) {
      publisherList.append(
        h(
          'article',
          { class: 'submission' },
          h(
            'div',
            { class: 'submission-head' },
            h('h3', { text: item.name }),
            h(
              'span',
              {
                class: `badge ${item.disabled ? 'rejected' : 'approved'}`,
                text: item.disabled ? '已停用' : '正常',
              },
            ),
          ),
          h('p', {
            class: 'muted small',
            text: `编号 ${item.id} · 令牌前缀 ${item.tokenPrefix} · 创建于 ${formatDate(item.createdAt)}`,
          }),
          h(
            'div',
            { class: 'submission-actions' },
            h(
              'button',
              {
                type: 'button',
                class: 'button secondary',
                onClick: () => togglePublisher(item),
              },
              item.disabled ? '启用' : '停用',
            ),
          ),
        ),
      );
    }
  }

  async function togglePublisher(item) {
    try {
      await apiRequest(
        `/v1/market/admin/publishers/${item.id}/${item.disabled ? 'enable' : 'disable'}`,
        { method: 'POST', headers: auth() },
      );
      await refreshPublishers();
    } catch (error) {
      setStatus(status, `操作失败：${error.message}`, 'error');
    }
  }

  async function createPublisher() {
    const name = publisherName.value.trim();
    if (!name) {
      setStatus(status, '请填写发布者名称。', 'error');
      return;
    }
    try {
      const data = await apiRequest('/v1/market/admin/publishers', {
        method: 'POST',
        headers: { ...auth(), 'Content-Type': 'application/json' },
        body: JSON.stringify({ name }),
      });
      publisherTokenBox.hidden = false;
      publisherTokenBox.textContent = `发布者「${data.name}」的令牌（只显示这一次，请立即安全保存）：\n${data.token}`;
      publisherName.value = '';
      setStatus(status, `已创建发布者 ${data.name}。`, 'success');
      await refreshPublishers();
    } catch (error) {
      setStatus(status, `创建失败：${error.message}`, 'error');
    }
  }

  async function refreshPending() {
    const data = await apiRequest('/v1/market/submissions?status=pending&limit=50', {
      headers: auth(),
    });
    renderPending(data.items);
  }

  async function refreshPublishers() {
    const data = await apiRequest('/v1/market/admin/publishers', { headers: auth() });
    renderPublishers(data.items);
  }

  async function connect() {
    adminToken = tokenInput.value.trim();
    if (!adminToken) {
      setStatus(status, '请填写管理员令牌。', 'error');
      return;
    }
    connectButton.disabled = true;
    setStatus(status, '加载中…');
    try {
      await Promise.all([refreshPending(), refreshPublishers()]);
      setStatus(status, '已连接。');
    } catch (error) {
      setStatus(status, `加载失败：${error.message}`, 'error');
    } finally {
      connectButton.disabled = false;
    }
  }

  app.append(
    h(
      'div',
      { class: 'page-head' },
      h('h1', { text: '市场管理' }),
      h('p', {
        class: 'muted',
        text: '审核待发布插件、管理发布者令牌。管理员令牌只保存在当前页面内存中。',
      }),
    ),
    h(
      'div',
      { class: 'toolbar' },
      tokenInput,
      connectButton,
    ),
    status,
    h(
      'div',
      { class: 'admin-grid' },
      h(
        'section',
        { class: 'panel' },
        h('h2', { text: '待审核投稿' }),
        h('p', { class: 'muted small', text: '通过后会立即进入公开目录；拒绝后可让发布者修改后重新投稿。' }),
        pendingList,
      ),
      h(
        'section',
        { class: 'panel' },
        h('h2', { text: '发布者' }),
        h('p', { class: 'muted small', text: '发布者用令牌提交插件。令牌只在创建时显示一次。' }),
        h(
          'div',
          { class: 'submission-actions' },
          publisherName,
          createPublisherButton,
        ),
        publisherTokenBox,
        publisherList,
      ),
    ),
  );
}

renderNav();
if (path === '/market/submit') renderSubmit();
else if (path === '/market/admin') renderAdmin();
else renderBrowse();
