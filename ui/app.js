const invoke = (cmd, args = {}) => window.__TAURI__.core.invoke(cmd, args);
const listen = (ev, fn) => window.__TAURI__?.event?.listen?.(ev, fn);
const $ = id => document.getElementById(id);

let tab = 'Dashboard';
let state = null;
let busy = false;
let refreshing = false;
let history = { cpu: [], ram: [], ports: [] };
let noticeTimer;
let editSave = null;
let logFilter = '';
let dbTab = 'mysql';
const downloading = {};
const downloadProgress = {};
const selectedVersions = {};

const menu = [
  ['▦', 'Dashboard'],
  ['◇', 'Environment'],
  ['▱', 'Databases'],
  ['▤', 'Projects'],
  ['▧', 'Logs'],
  ['⚒', 'Tools'],
  ['⚙', 'Settings']
];
const labels = {
  php: 'PHP',
  nodejs: 'Node.js',
  mysql: 'MySQL',
  postgresql: 'PostgreSQL',
  nginx: 'Nginx',
  redis: 'Redis'
};
const svcIcons = {
  php: ['PHP', '#777bb4', '#fff'],
  nodejs: ['JS', '#3c873a', '#fff'],
  mysql: ['MY', '#00758f', '#fff'],
  postgresql: ['PG', '#336791', '#fff'],
  nginx: ['NX', '#009639', '#fff'],
  redis: ['RD', '#d82c20', '#fff']
};
const defaultPorts = {
  php: '127.0.0.1:9000',
  nodejs: 'Port 3000',
  mysql: 'Port 3306',
  postgresql: 'Port 5432',
  nginx: 'Port 80',
  redis: 'Port 6379'
};
const order = ['php', 'nodejs', 'mysql', 'postgresql', 'nginx', 'redis'];

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function btn(text, fn, cls = '', disabled = false) {
  const b = el('button', cls, text);
  b.disabled = disabled;
  b.onclick = fn;
  return b;
}

function notify(t) {
  $('notice').textContent = String(t);
  $('notice').style.display = 'block';
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => ($('notice').style.display = 'none'), 7000);
}

async function act(fn) {
  if (busy) return;
  busy = true;
  try {
    await fn();
  } catch (e) {
    notify(e);
  } finally {
    busy = false;
    await refresh();
  }
}

function servicePortText(m) {
  if (m.port) return m.name === 'php' ? `127.0.0.1:${m.port}` : `Port ${m.port}`;
  const args = m.arguments || '';
  if (m.name === 'php' && args.includes('127.0.0.1:')) {
    const match = args.match(/127\.0\.0\.1:\d+/);
    if (match) return match[0];
  }
  const portMatch = args.match(/(?:--port[=\s]+|-p\s+)(\d+)/);
  if (portMatch) return 'Port ' + portMatch[1];
  return defaultPorts[m.name] || 'Ready';
}

function formatProgressText(name) {
  const p = downloadProgress[name];
  if (!p) return `Downloading ${downloading[name]}...`;
  if (p.percent !== null && p.percent !== undefined) return `Downloading ${p.percent}%`;
  const mb = (p.downloaded / (1024 * 1024)).toFixed(1);
  return `Downloading ${mb} MB`;
}

async function downloadVersion(name, version, replaceOld = false) {
  if (downloading[name]) return;
  downloading[name] = version;
  delete downloadProgress[name];
  render();
  notify(`${replaceOld ? 'Updating' : 'Downloading'} ${labels[name] || name} ${version}...`);
  try {
    const msg = await invoke('download_runtime', { name, version, replaceOld });
    selectedVersions[name] = version;
    notify(msg);
  } catch (e) {
    notify(`Download failed: ${e}`);
  } finally {
    delete downloading[name];
    delete downloadProgress[name];
    await refresh();
    render();
  }
}

function formatProgressMeta(name) {
  const p = downloadProgress[name];
  if (!p) return 'Connecting...';
  const dlMb = (p.downloaded / (1024 * 1024)).toFixed(1);
  if (p.total && p.percent !== null && p.percent !== undefined) {
    const totMb = (p.total / (1024 * 1024)).toFixed(1);
    return `${p.percent}% (${dlMb} / ${totMb} MB)`;
  }
  return `${dlMb} MB`;
}

listen('download-progress', event => {
  const p = event.payload;
  if (!p || !p.service) return;
  downloadProgress[p.service] = p;
  const activeBtn = document.querySelector(`[data-dl-btn="${p.service}"]`);
  if (activeBtn) activeBtn.textContent = formatProgressText(p.service);
  const metaEl = document.querySelector(`[data-dl-meta="${p.service}"]`);
  if (metaEl) metaEl.textContent = formatProgressMeta(p.service);
  const fillEl = document.querySelector(`[data-dl-fill="${p.service}"]`);
  if (fillEl && p.percent !== null && p.percent !== undefined) {
    fillEl.style.width = `${p.percent}%`;
  }
});

function navigation() {
  $('nav').replaceChildren(
    ...menu.map(([icon, name]) =>
      btn(
        icon + '  ' + name,
        () => {
          tab = name;
          navigation();
          render();
        },
        tab === name ? 'active' : ''
      )
    )
  );
}

function serviceRow(s, i) {
  const m = s.module;
  const avail = s.available_versions || [];
  const defaultTarget = s.installed
    ? m.version
    : (avail[0] ? avail[0].version : m.version);
  const chosenVer = selectedVersions[m.name] || defaultTarget;
  const chosenObj = avail.find(v => v.version === chosenVer);
  const chosenInstalled = chosenObj ? chosenObj.installed : (chosenVer === m.version && s.installed);
  const latestNotInstalled = avail.find(v => !v.installed);
  const isDownloading = Boolean(downloading[m.name]);

  const row = el('div', 'service');
  const n = el('div', 'svcname');
  const [badgeText, badgeBg, badgeFg] = svcIcons[m.name] || ['SV', '#444', '#fff'];
  const iconBadge = el('span', 'svc-icon', badgeText);
  iconBadge.style.background = badgeBg;
  iconBadge.style.color = badgeFg;

  const verText = s.installed ? m.version : 'Not downloaded';
  n.append(
    el('span', 'number', i + 1 + '.'),
    iconBadge,
    el('span', '', labels[m.name] || m.name),
    el('span', 'muted', verText)
  );

  const p = el('div', 'port');
  p.append(
    el('span', 'dot ' + (s.running ? 'on' : '')),
    document.createTextNode(s.installed ? servicePortText(m) : 'Not installed')
  );

  const statusText = s.running
    ? 'Active'
    : !s.installed
      ? 'Not installed'
      : 'Stopped';
  const statusCls = 'pill ' + (s.running ? 'on' : !s.installed ? 'warn' : '');
  const status = el('span', statusCls, statusText);

  const actions = el('div', 'actions');

  const verSelect = el('select', 'ver-select');
  verSelect.disabled = s.running || isDownloading;
  verSelect.title = 'Select version';
  for (const v of avail) {
    const opt = el('option');
    opt.value = v.version;
    opt.textContent = v.installed ? `${v.label} ✓` : `${v.label} (not installed)`;
    if (v.version === chosenVer) opt.selected = true;
    verSelect.append(opt);
  }
  if (!avail.some(v => v.version === chosenVer)) {
    const opt = el('option');
    opt.value = chosenVer;
    opt.textContent = chosenVer;
    opt.selected = true;
    verSelect.append(opt);
  }
  verSelect.onchange = async () => {
    const nextVer = verSelect.value;
    selectedVersions[m.name] = nextVer;
    const match = avail.find(v => v.version === nextVer);
    if (match && match.installed) {
      await act(() => invoke('select_version', { name: m.name, version: nextVer }));
    } else {
      render();
    }
  };

  let downloadBtn = null;
  if (isDownloading) {
    downloadBtn = btn(formatProgressText(m.name), () => {}, 'primary', true);
    downloadBtn.setAttribute('data-dl-btn', m.name);
  } else if (!chosenInstalled && avail.some(v => v.version === chosenVer)) {
    downloadBtn = btn(`Download ${chosenVer}`, () => downloadVersion(m.name, chosenVer, false), 'primary', s.running);
  } else if (latestNotInstalled && latestNotInstalled.version !== m.version) {
    downloadBtn = btn(
      `Update (${latestNotInstalled.version})`,
      () => downloadVersion(m.name, latestNotInstalled.version, true),
      '',
      s.running
    );
  }

  actions.append(
    btn('Start', () => act(() => invoke('control', { name: m.name, action: 'start' })), '', s.running || !s.supported || !s.installed || isDownloading),
    btn('Stop', () => act(() => invoke('control', { name: m.name, action: 'stop' })), 'danger', !s.running),
    btn('Setting', () => editService(m), '', s.running || isDownloading),
    btn('Restart', () => act(() => invoke('control', { name: m.name, action: 'restart' })), '', !s.running),
    verSelect
  );
  if (s.installed && ['mysql', 'postgresql'].includes(m.name)) {
    actions.append(btn('DB Manager ↗', () => act(() => invoke('open_cli', { name: m.name })), '', isDownloading));
  } else if (s.installed) {
    actions.append(btn('CLI', () => act(() => invoke('open_cli', { name: m.name })), '', isDownloading));
  }
  if (downloadBtn) actions.append(downloadBtn);
  if (chosenInstalled && !isDownloading) {
    const rmBtn = btn(
      '×',
      () => act(async () => {
        const msg = await invoke('remove_runtime', { name: m.name, version: chosenVer });
        delete selectedVersions[m.name];
        notify(msg);
      }),
      'danger',
      s.running
    );
    rmBtn.title = `Remove ${labels[m.name] || m.name} ${chosenVer}`;
    actions.append(rmBtn);
  }

  row.append(n, p, status, actions);
  if (isDownloading) {
    const prog = el('div', 'dl-progress');
    const meta = el('div', 'dl-progress-meta');
    const rightMeta = el('span', '', formatProgressMeta(m.name));
    rightMeta.setAttribute('data-dl-meta', m.name);
    meta.append(
      el('span', '', `Downloading ${labels[m.name] || m.name} ${downloading[m.name]}...`),
      rightMeta
    );
    const bar = el('div', 'dl-bar');
    const fill = el('div', 'dl-fill');
    fill.setAttribute('data-dl-fill', m.name);
    const pct = downloadProgress[m.name]?.percent;
    fill.style.width = (pct !== null && pct !== undefined ? pct : 8) + '%';
    bar.append(fill);
    prog.append(meta, bar);
    row.append(prog);
  }
  return row;
}

function sorted() {
  return [...(state?.services || [])].sort(
    (a, b) => order.indexOf(a.module.name) - order.indexOf(b.module.name)
  );
}

function all(action) {
  return act(async () => {
    for (const s of sorted().filter(
      s => s.supported && s.installed && (action === 'start' ? !s.running : s.running)
    )) {
      try {
        await invoke('control', { name: s.module.name, action });
      } catch (e) {
        notify(labels[s.module.name] + ': ' + e);
      }
    }
  });
}

function logPanel() {
  const box = el('section', 'log-panel');
  const header = el('div', 'log-header');
  header.append(el('span', '', 'Logs'));

  const controls = el('div', 'log-controls');
  const filterSel = el('select', 'log-filter');
  const allOpt = el('option');
  allOpt.value = '';
  allOpt.textContent = 'All services';
  filterSel.append(allOpt);
  for (const name of order) {
    const opt = el('option');
    opt.value = name;
    opt.textContent = labels[name] || name;
    if (logFilter === name) opt.selected = true;
    filterSel.append(opt);
  }
  filterSel.onchange = () => {
    logFilter = filterSel.value;
    render();
  };

  const clearBtn = btn('Clear', () => act(async () => {
    await invoke('clear_logs', { service: logFilter || null });
    notify('Logs cleared');
  }));

  controls.append(filterSel, clearBtn);
  header.append(controls);

  const pre = el('pre', '', 'Loading…');
  box.append(header, pre);
  invoke('logs', { service: logFilter || null })
    .then(t => (pre.textContent = t || 'No service logs yet.'))
    .catch(e => (pre.textContent = String(e)));
  return box;
}

function metric(title, series, max) {
  const box = el('div', 'metric');
  box.append(el('strong', '', title));
  const c = el('canvas');
  c.width = 360;
  c.height = 125;
  box.append(c);
  const g = c.getContext('2d');
  g.strokeStyle = '#38364f';
  for (let i = 1; i <= 4; i++) {
    g.beginPath();
    g.moveTo(0, i * 25);
    g.lineTo(360, i * 25);
    g.stroke();
  }
  if (series.length) {
    g.beginPath();
    series.forEach((v, i) => {
      const x = (i * 360) / Math.max(1, series.length - 1);
      const y = 116 - Math.min(v / max, 1) * 100;
      i ? g.lineTo(x, y) : g.moveTo(x, y);
    });
    g.strokeStyle = '#9280e7';
    g.lineWidth = 2;
    g.stroke();
  }
  return box;
}

function render() {
  const view = $('view');
  view.replaceChildren();
  if (tab === 'Dashboard') {
    const tool = el('div', 'toolbar');
    tool.append(
      btn('Start All', () => all('start'), 'primary'),
      btn('Stop All', () => all('stop'), 'danger'),
      el('span', 'status', state?.services.some(s => s.running) ? '● System Running' : '○ System Stopped')
    );
    view.append(tool, el('h2', '', 'Active Services'));
    sorted().forEach((s, i) => view.append(serviceRow(s, i)));
    const activePorts = state?.services.filter(s => s.running).length || 0;
    const metrics = el('div', 'metrics');
    metrics.append(
      metric('CPU Usage (' + (state?.cpu || 0).toFixed(1) + '%)', history.cpu, 100),
      metric('RAM Usage (' + (state?.ram_mb || 0) + 'MB)', history.ram, Math.max(64, ...history.ram) * 1.25),
      metric('Local Ports (' + activePorts + ')', history.ports, 6)
    );
    view.append(metrics, logPanel());
  } else if (tab === 'Environment') {
    view.append(el('h2', '', tab));
    sorted()
      .filter(s => !['mysql', 'postgresql', 'redis'].includes(s.module.name))
      .forEach((s, i) => view.append(serviceRow(s, i)));
    view.append(el('p', 'muted', 'Click Download to install a runtime version in 1 click, or choose an installed version from the dropdown.'));
  } else if (tab === 'Databases') {
    view.append(el('h2', '', 'Databases'));
    const subtabs = el('div', 'subtabs');
    for (const eng of ['mysql', 'postgresql', 'redis']) {
      subtabs.append(
        btn(labels[eng], () => {
          dbTab = eng;
          render();
        }, dbTab === eng ? 'active' : '')
      );
    }
    view.append(subtabs);

    const svc = sorted().find(s => s.module.name === dbTab);
    const topBar = el('div', 'toolbar db-toolbar');
    const info = el('div', 'svcname');
    const [badgeText, badgeBg, badgeFg] = svcIcons[dbTab] || ['DB', '#444', '#fff'];
    const iconBadge = el('span', 'svc-icon', badgeText);
    iconBadge.style.background = badgeBg;
    iconBadge.style.color = badgeFg;
    info.append(
      iconBadge,
      el('strong', '', labels[dbTab]),
      el('span', 'muted', svc?.installed ? `${svc.module.version} · ${servicePortText(svc.module)}` : 'Not installed'),
      el('span', 'pill ' + (svc?.running ? 'on' : !svc?.installed ? 'warn' : ''), svc?.running ? 'Active' : !svc?.installed ? 'Not installed' : 'Stopped')
    );

    const dbActions = el('div', 'actions');
    if (svc && !svc.installed) {
      const firstVer = svc.available_versions?.[0]?.version;
      if (firstVer) {
        dbActions.append(btn(`Download ${firstVer}`, () => downloadVersion(dbTab, firstVer, false), 'primary', Boolean(downloading[dbTab])));
      }
    } else if (svc) {
      dbActions.append(
        btn('Start', () => act(() => invoke('control', { name: dbTab, action: 'start' })), 'primary', svc.running),
        btn('Stop', () => act(() => invoke('control', { name: dbTab, action: 'stop' })), 'danger', !svc.running),
        btn('Open CLI', () => act(() => invoke('open_cli', { name: dbTab }))),
        btn('Refresh', render, '', !svc.running)
      );
    }
    topBar.append(info, dbActions);
    view.append(topBar);

    if (!svc?.installed) {
      view.append(el('div', 'panel muted', `${labels[dbTab]} is not installed yet. Click Download above to install it.`));
    } else if (!svc.running) {
      view.append(el('div', 'panel muted', `${labels[dbTab]} is stopped. Click Start above to manage databases.`));
    } else {
      if (dbTab === 'mysql' || dbTab === 'postgresql') {
        const form = el('form', 'db-form');
        const input = el('input');
        input.placeholder = 'New database name (e.g. app_db)';
        input.required = true;
        const createBtn = el('button', 'primary', 'Create Database');
        createBtn.type = 'submit';
        form.onsubmit = async e => {
          e.preventDefault();
          const dbName = input.value.trim();
          if (!dbName) return;
          await act(async () => {
            notify(await invoke('db_create', { engine: dbTab, name: dbName }));
            render();
          });
        };
        form.append(input, createBtn);
        view.append(form);
      } else if (dbTab === 'redis') {
        const flushRow = el('div', 'db-form');
        flushRow.append(btn('Flush DB', () => act(async () => {
          notify(await invoke('db_drop', { engine: 'redis', name: '__FLUSHDB__' }));
          render();
        }), 'danger'));
        view.append(flushRow);
      }

      const listPanel = el('section', 'panel', 'Loading...');
      view.append(listPanel);
      const sysDbs = ['information_schema', 'mysql', 'performance_schema', 'sys', 'postgres'];
      invoke('db_list', { engine: dbTab })
        .then(items => {
          listPanel.replaceChildren();
          if (!items.length) {
            listPanel.append(el('p', 'muted', dbTab === 'redis' ? 'No keys in current Redis DB.' : 'No databases found.'));
            return;
          }
          for (const item of items) {
            const row = el('div', 'db-item');
            const isSys = dbTab !== 'redis' && sysDbs.includes(item);
            row.append(
              el('span', '', (dbTab === 'redis' ? '🔑 ' : '🗄 ') + item),
              btn(
                dbTab === 'redis' ? 'Delete' : 'Drop',
                () => act(async () => {
                  notify(await invoke('db_drop', { engine: dbTab, name: item }));
                  render();
                }),
                'danger',
                isSys
              )
            );
            listPanel.append(row);
          }
        })
        .catch(e => {
          listPanel.textContent = String(e);
        });
    }
  } else if (tab === 'Projects') {
    view.append(el('h2', '', 'Projects'), btn('Refresh folders', render));
    const panel = el('section', 'panel', 'Loading…');
    view.append(panel);
    invoke('projects')
      .then(items => {
        panel.replaceChildren();
        if (!items.length) panel.append(el('p', 'muted', 'Add folders under projects/'));
        for (const p of items) {
          const row = el('div', 'project');
          row.append(
            el('strong', '', '▤ ' + p.name),
            el('span', 'muted', p.port ? '127.0.0.1:' + p.port : 'Port not configured'),
            btn('Port settings', () => editPort(p)),
            btn('Open website', () => act(() => invoke('open_project', { name: p.name })), '', !p.port)
          );
          panel.append(row);
        }
        panel.append(el('p', 'muted', 'Start the project server separately on its configured port.'));
      })
      .catch(e => (panel.textContent = String(e)));
  } else if (tab === 'Logs') {
    view.append(el('h2', '', 'Service logs'), logPanel());
  } else if (tab === 'Tools') {
    const panel = el('section', 'panel');
    panel.append(
      el('h2', '', 'CLI & Database Tools'),
      el('p', 'muted', 'Open a terminal with PATH configured for any installed runtime:')
    );
    const row = el('div', 'actions');
    row.style.justifyContent = 'flex-start';
    for (const s of sorted()) {
      row.append(
        btn(
          (labels[s.module.name] || s.module.name) + ' CLI',
          () => act(() => invoke('open_cli', { name: s.module.name })),
          '',
          !s.installed
        )
      );
    }
    panel.append(row);
    view.append(panel);
  } else {
    const panel = el('section', 'panel');
    panel.append(
      el('h2', '', 'Software Update'),
      el('p', 'muted', 'Installed: ' + (state?.version || '') + ' · Preview channel'),
      btn(
        'Check for updates',
        () =>
          act(async () => {
            const v = await invoke('check_update');
            notify(v ? 'Available: ' + v : 'No newer compatible release');
            if (v) {
              const install = btn(
                'Download and install',
                () => act(async () => notify(await invoke('install_update'))),
                'primary'
              );
              panel.append(install);
            }
          }),
        'primary'
      )
    );
    view.append(panel);
  }
}

const sizeLimitLabels = {
  mysql: 'Max Packet Size (MB)',
  php: 'Max Upload / Post Size (MB)',
  redis: 'Max Memory Limit (MB)',
  postgresql: 'Max WAL Size (MB)'
};

function edit(title, fields, save) {
  $('edit-title').textContent = title;
  $('fields').replaceChildren();
  for (const [key, value, type, labelText] of fields) {
    const label = el('label', '', labelText || key);
    const input = el(type === 'textarea' ? 'textarea' : 'input');
    input.name = key;
    if (type === 'number') input.type = 'number';
    input.value = value ?? '';
    label.append(input);
    $('fields').append(label);
  }
  editSave = save;
  $('editor').showModal();
}

function editService(m) {
  const fields = [
    ['port', m.port || 3000, 'number', 'Port'],
    ['version', m.version, 'text', 'Version'],
    ['executable', m.executable, 'text', 'Executable'],
    ['arguments', m.arguments, 'textarea', 'Arguments'],
    ['cwd', m.cwd, 'text', 'Working Directory']
  ];
  if (sizeLimitLabels[m.name]) {
    fields.splice(1, 0, ['max_size_mb', m.max_size_mb ?? '', 'number', sizeLimitLabels[m.name]]);
  }
  edit(labels[m.name] + ' settings', fields, v => {
    const port = Number(v.port);
    if (!Number.isInteger(port) || port < 1 || port > 65535) throw Error('Invalid port');
    const maxSize = v.max_size_mb !== undefined && v.max_size_mb !== '' ? Number(v.max_size_mb) : null;
    if (maxSize !== null && (!Number.isInteger(maxSize) || maxSize < 1)) throw Error('Invalid size limit (MB)');
    return invoke('save_service', {
      module: {
        ...m,
        ...v,
        port,
        max_size_mb: maxSize
      }
    });
  });
}

function editPort(p) {
  edit(p.name + ' port', [['port', p.port || 8080]], v => {
    const port = Number(v.port);
    if (!Number.isInteger(port) || port < 1 || port > 65535) throw Error('Invalid port');
    return invoke('set_port', { name: p.name, port });
  });
}

$('cancel').onclick = () => $('editor').close();
$('form').onsubmit = async e => {
  e.preventDefault();
  const vals = Object.fromEntries(new FormData(e.target));
  try {
    await editSave(vals);
    $('editor').close();
    await refresh();
    render();
  } catch (e) {
    notify(e);
  }
};

async function refresh() {
  if (refreshing) return;
  refreshing = true;
  try {
    state = await invoke('snapshot');
    $('version').textContent = 'VELO v' + state.version;
    history.cpu.push(state.cpu);
    history.ram.push(state.ram_mb);
    history.ports.push(state.services.filter(s => s.running).length);
    for (const a of Object.values(history)) if (a.length > 45) a.shift();
    const activeTag = document.activeElement?.tagName;
    if (
      !busy &&
      !$('editor').open &&
      activeTag !== 'SELECT' &&
      ['Dashboard', 'Environment', 'Logs'].includes(tab)
    ) {
      render();
    }
  } catch (e) {
    notify(e);
  } finally {
    refreshing = false;
  }
}

navigation();
render();
refresh();
setInterval(refresh, 2000);
