(() => {
  const root = document.documentElement;
  const main = document.querySelector('main');
  const commandBar = document.querySelector('[data-command-bar]');
  const helpDialog = document.getElementById('help-dialog');
  const statusMessage = document.querySelector('[data-status-message]');
  const language = root.lang === 'pt-BR' ? 'pt' : 'en';

  const text = (pt, en) => (language === 'pt' ? pt : en);

  const setStatus = message => {
    if (statusMessage) statusMessage.textContent = message;
  };

  // Theme switcher
  const themeTabs = [...document.querySelectorAll('[data-theme-tab]')];
  const applyTheme = theme => {
    root.dataset.theme = theme;
    localStorage.setItem('partnest-theme', theme);
    themeTabs.forEach(tab => tab.classList.toggle('active', tab.dataset.themeTab === theme));
  };
  themeTabs.forEach(tab => tab.addEventListener('click', () => applyTheme(tab.dataset.themeTab)));
  applyTheme(localStorage.getItem('partnest-theme') || 'light');

  // Active navigation links
  const currentPath = window.location.pathname;
  document.querySelectorAll('.sidebar a, .top-tabs a').forEach(link => {
    const path = link.getAttribute('href');
    if (!path || path.includes('#')) return;
    const active = path === '/'
      ? currentPath === '/'
      : currentPath === path || currentPath.startsWith(`${path}/`);
    link.classList.toggle('active', active);
    if (active) link.setAttribute('aria-current', 'page');
  });

  // Keep the last list URL so Back links return with filters preserved.
  const rememberScreen = () => {
    try {
      sessionStorage.setItem('partnest-last-screen', window.location.pathname + window.location.search);
    } catch (_) {}
  };
  document.querySelectorAll('form').forEach(form => form.addEventListener('submit', rememberScreen));
  document.querySelectorAll('a[data-back-link]').forEach(link => {
    try {
      const last = sessionStorage.getItem('partnest-last-screen');
      if (!last) return;
      const target = new URL(last, window.location.origin);
      const href = new URL(link.getAttribute('href'), window.location.origin);
      if (target.pathname === href.pathname) {
        link.setAttribute('href', `${target.pathname}${target.search}`);
      }
    } catch (_) {}
  });

  // Open global dialogs from command bar buttons
  document.querySelectorAll('[data-open-dialog]').forEach(button => {
    button.addEventListener('click', () => {
      const menu = button.closest('details.row-menu');
      if (menu) menu.open = false;
      const dialog = document.getElementById(button.dataset.openDialog);
      if (dialog && typeof dialog.showModal === 'function') dialog.showModal();
    });
  });

  // Row action dropdown menus positioned in the viewport so table scrolling
  // and overflow never clip them.
  root.classList.add('has-row-menu-js');
  const rowMenus = [...document.querySelectorAll('details.row-menu')];
  const closeRowMenus = except => {
    rowMenus.forEach(menu => {
      if (menu !== except && menu.open) menu.open = false;
    });
  };
  const positionRowMenu = menu => {
    const summary = menu.querySelector('summary');
    const panel = menu.querySelector('.row-menu-panel');
    if (!summary || !panel) return;
    const rect = summary.getBoundingClientRect();
    panel.style.left = '0px';
    panel.style.top = '0px';
    const panelRect = panel.getBoundingClientRect();
    const margin = 8;
    let left = rect.right - panelRect.width;
    left = Math.max(margin, Math.min(left, window.innerWidth - panelRect.width - margin));
    let top = rect.bottom + 4;
    if (top + panelRect.height > window.innerHeight - margin) {
      top = Math.max(margin, rect.top - panelRect.height - 4);
    }
    panel.style.left = `${left}px`;
    panel.style.top = `${top}px`;
  };
  rowMenus.forEach(menu => {
    menu.addEventListener('toggle', () => {
      if (!menu.open) return;
      closeRowMenus(menu);
      positionRowMenu(menu);
    });
  });
  document.addEventListener('click', event => {
    if (!event.target.closest('details.row-menu')) closeRowMenus();
  });
  document.addEventListener('scroll', event => {
    if (event.target instanceof Element && event.target.closest('.row-menu-panel')) return;
    closeRowMenus();
  }, true);
  window.addEventListener('resize', () => closeRowMenus());

  // Close dialogs on backdrop click and restore focus to opener
  const dialogs = [...document.querySelectorAll('dialog')];
  dialogs.forEach(dialog => {
    dialog.addEventListener('click', event => {
      if (event.target === dialog) dialog.close();
    });
  });
  document.querySelectorAll('[data-close-dialog]').forEach(button => {
    button.addEventListener('click', () => button.closest('dialog')?.close());
  });

  // Turn server-rendered details panels into command-bar buttons + dialogs.
  const panels = [...document.querySelectorAll('details.panel')];
  if (main && commandBar) {
    panels.forEach((panel, index) => {
      const summary = panel.querySelector('summary');
      const form = panel.querySelector('form');
      if (!summary || !form) return;
      const modal = document.createElement('dialog');
      modal.className = 'modal';
      modal.id = `modal-${panel.id || index}`;
      const header = document.createElement('div');
      header.className = 'modal-header';
      const title = document.createElement('h2');
      title.textContent = summary.textContent.trim();
      const close = document.createElement('button');
      close.className = 'modal-close';
      close.type = 'button';
      close.setAttribute('aria-label', text('Fechar', 'Close'));
      close.textContent = '×';
      close.addEventListener('click', () => modal.close());
      header.append(title, close);
      modal.append(header, form);
      document.body.append(modal);
      const open = document.createElement('button');
      open.type = 'button';
      open.className = 'button secondary';
      open.textContent = summary.textContent.trim();
      open.addEventListener('click', () => modal.showModal());
      commandBar.append(open);
      panel.remove();
      if (window.location.hash === `#${panel.id}`) modal.showModal();
    });
  }

  // Internal command-bar buttons: search, refresh, help, dashboard.
  if (commandBar) {
    const searchInput = document.querySelector('input[name="search"]');
    if (searchInput) {
      const searchButton = document.createElement('button');
      searchButton.type = 'button';
      searchButton.className = 'button secondary';
      searchButton.textContent = `${text('Buscar', 'Search')} /`;
      searchButton.addEventListener('click', () => {
        searchInput.focus();
        searchInput.select();
      });
      commandBar.append(searchButton);
    }

    const refreshButton = document.createElement('button');
    refreshButton.type = 'button';
    refreshButton.className = 'button secondary';
    refreshButton.textContent = `${text('Atualizar', 'Refresh')} r`;
    refreshButton.addEventListener('click', () => window.location.reload());
    commandBar.append(refreshButton);

    const helpButton = document.createElement('button');
    helpButton.type = 'button';
    helpButton.className = 'button secondary';
    helpButton.textContent = `${text('Ajuda', 'Help')} ?`;
    helpButton.addEventListener('click', () => {
      if (helpDialog && typeof helpDialog.showModal === 'function') helpDialog.showModal();
    });
    commandBar.append(helpButton);

    const hint = document.createElement('span');
    hint.className = 'command-hint';
    hint.textContent = text('1-5 telas · / buscar · r atualizar · ? ajuda', '1-5 screens · / search · r refresh · ? help');
    commandBar.append(hint);
  }

  // Confirmation for destructive actions.
  document.querySelectorAll('form').forEach(form => {
    form.addEventListener('submit', event => {
      const danger = form.querySelector('button.danger, .danger[type="submit"]');
      if (!danger) return;
      const label = danger.textContent.trim() || text('Excluir', 'Delete');
      const message = text(`Confirmar "${label}"?`, `Confirm "${label}"?`);
      if (!window.confirm(message)) event.preventDefault();
    });
  });

  // Client-side sorting for data tables.
  const tables = [...document.querySelectorAll('.table-wrap table')];
  tables.forEach((table, tableIndex) => {
    const body = table.tBodies[0];
    if (!body) return;
    const headers = [...table.querySelectorAll('thead th')];
    headers.forEach((header, columnIndex) => {
      if (header.classList.contains('no-sort')) return;
      if (header.querySelector('input, select, button, form')) return;
      header.classList.add('sortable');
      header.title = text('Clique para ordenar', 'Click to sort');
      header.addEventListener('click', () => {
        const current = header.dataset.sort;
        const ascending = current !== 'asc';
        headers.forEach(other => delete other.dataset.sort);
        header.dataset.sort = ascending ? 'asc' : 'desc';
        const rows = [...body.rows].filter(row => row.cells.length > columnIndex);
        rows.sort((left, right) => {
          const leftText = left.cells[columnIndex]?.textContent.trim() ?? '';
          const rightText = right.cells[columnIndex]?.textContent.trim() ?? '';
          const leftNumber = Number(leftText.replace(/[^0-9.-]/g, ''));
          const rightNumber = Number(rightText.replace(/[^0-9.-]/g, ''));
          const compare = Number.isFinite(leftNumber) && Number.isFinite(rightNumber) && leftText.match(/^[-+]?[0-9.,]+$/) && rightText.match(/^[-+]?[0-9.,]+$/)
            ? leftNumber - rightNumber
            : leftText.localeCompare(rightText, language === 'pt' ? 'pt-BR' : 'en', { numeric: true });
          return ascending ? compare : -compare;
        });
        rows.forEach(row => body.append(row));
        selectRow(table, 0, false);
      });
    });
    table.dataset.tableIndex = String(tableIndex);
  });

  let selectedTable = tables[0] ?? null;
  let selectedIndex = selectedTable ? 0 : 0;

  const selectableRows = table => [...table.tBodies[0]?.rows ?? []].filter(row => row.cells.length > 1);

  function saveSelection(table) {
    if (!table) return;
    const rows = selectableRows(table);
    const selected = rows.findIndex(row => row.classList.contains('selected'));
    try {
      sessionStorage.setItem(`partnest-row-${window.location.pathname}${window.location.search}`, String(selected));
    } catch (_) {}
  }

  function selectRow(table, index, scroll = true) {
    if (!table) return;
    const rows = selectableRows(table);
    rows.forEach(row => row.classList.remove('selected'));
    if (!rows.length) {
      selectedIndex = -1;
      return;
    }
    selectedIndex = Math.max(0, Math.min(index, rows.length - 1));
    const row = rows[selectedIndex];
    row.classList.add('selected');
    if (scroll) row.scrollIntoView({ block: 'nearest' });
    saveSelection(table);
  }

  tables.forEach(table => {
    table.tBodies[0]?.addEventListener('click', event => {
      if (event.target.closest('details.row-menu, dialog')) return;
      const row = event.target.closest('tr');
      if (!row || !table.tBodies[0].contains(row)) return;
      const rows = selectableRows(table);
      const index = rows.indexOf(row);
      if (index >= 0) {
        selectedTable = table;
        selectRow(table, index);
      }
    });
    table.tBodies[0]?.addEventListener('dblclick', event => {
      if (event.target.closest('details.row-menu, dialog, a, button, input, select')) return;
      const row = event.target.closest('tr');
      if (!row) return;
      const link = row.querySelector('a[href]');
      if (link) link.click();
    });
  });

  if (selectedTable) {
    let initialIndex = 0;
    try {
      const saved = Number(sessionStorage.getItem(`partnest-row-${window.location.pathname}${window.location.search}`));
      if (Number.isInteger(saved) && saved >= 0) initialIndex = saved;
    } catch (_) {}
    selectRow(selectedTable, initialIndex, false);
  }

  const isTyping = target =>
    target instanceof HTMLElement &&
    (target.matches('input, textarea, select, [contenteditable="true"]') || target.isContentEditable);

  const anyDialogOpen = () => dialogs.some(dialog => dialog.open);

  document.addEventListener('keydown', event => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.key === 'Escape' && rowMenus.some(menu => menu.open)) {
      closeRowMenus();
      event.preventDefault();
      return;
    }
    if (anyDialogOpen()) return;
    if (isTyping(event.target)) {
      if (event.key === 'Escape') event.target.blur();
      return;
    }

    if (event.key === '/') {
      const searchInput = document.querySelector('input[name="search"]');
      if (searchInput) {
        event.preventDefault();
        searchInput.focus();
        searchInput.select();
      }
      return;
    }

    if (event.key === '?') {
      event.preventDefault();
      if (helpDialog && typeof helpDialog.showModal === 'function') helpDialog.showModal();
      return;
    }

    if (event.key === 'r') {
      event.preventDefault();
      setStatus(text('Atualizando...', 'Refreshing...'));
      window.location.reload();
      return;
    }

    const routes = {
      '1': '/parts',
      '2': '/stock',
      '3': '/boards',
      '4': '/builds',
      '5': '/movements',
      p: '/parts',
      s: '/stock',
      b: '/boards',
      m: '/builds',
    };
    if (routes[event.key]) {
      event.preventDefault();
      window.location.href = routes[event.key];
      return;
    }

    if (event.key === 'd') {
      event.preventDefault();
      window.location.href = '/';
      return;
    }

    if (event.key === 'a') {
      event.preventDefault();
      const firstAction = commandBar?.querySelector('button');
      firstAction?.focus();
      return;
    }

    if (selectedTable && ['ArrowDown', 'ArrowUp', 'Home', 'End', 'Enter'].includes(event.key)) {
      const rows = selectableRows(selectedTable);
      if (!rows.length) return;
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault();
        const current = selectedIndex < 0 ? 0 : selectedIndex;
        const delta = event.key === 'ArrowDown' ? 1 : -1;
        selectedIndex = Math.max(0, Math.min(rows.length - 1, current + (delta < 0 && selectedIndex < 0 ? 0 : delta)));
        selectRow(selectedTable, selectedIndex);
      } else if (event.key === 'Home') {
        event.preventDefault();
        selectedIndex = 0;
        selectRow(selectedTable, 0);
      } else if (event.key === 'End') {
        event.preventDefault();
        selectedIndex = rows.length - 1;
        selectRow(selectedTable, selectedIndex);
      } else if (event.key === 'Enter') {
        const row = rows[selectedIndex];
        const link = row?.querySelector('a.button, a[href]');
        if (link) {
          event.preventDefault();
          link.click();
        }
      }
    }
  });

  if (selectedTable) {
    const count = selectableRows(selectedTable).length;
    setStatus(text(`${count} linha(s) na tabela atual`, `${count} row(s) in current table`));
  } else {
    setStatus(text('Pronto', 'Ready'));
  }
})();
