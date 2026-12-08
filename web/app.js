(() => {
  document.querySelectorAll('dialog.modal').forEach(dialog => {
    dialog.addEventListener('click', event => {
      if (event.target === dialog) dialog.close();
    });
  });

  document.querySelectorAll('.table-wrap table').forEach(table => {
    table.querySelectorAll('tbody tr').forEach(row => {
      row.querySelectorAll('td').forEach((cell, index) => {
        if (index > 1 && !cell.querySelector('input, select, button, a')) {
          cell.classList.add('numeric-cell');
        }
      });
    });
  });
})();
