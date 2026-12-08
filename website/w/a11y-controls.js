/** Parallel accessible controls for the canvas workspace (GPUI paints to <canvas>). */
const labels = {
  region: ['辅助功能', 'Accessibility'],
  newNote: ['新建笔记', 'New Note'],
};

function text(english, pair) {
  return english ? pair[1] : pair[0];
}

export function installA11yControls({english, createNote}) {
  let root = document.getElementById('fei-a11y-controls');
  if (!root) {
    root = document.createElement('nav');
    root.id = 'fei-a11y-controls';
    root.className = 'fei-a11y-controls';
    document.body.append(root);
  }
  root.setAttribute('aria-label', text(english, labels.region));

  let button = document.getElementById('fei-a11y-new-note');
  if (!button) {
    button = document.createElement('button');
    button.id = 'fei-a11y-new-note';
    button.type = 'button';
    button.className = 'fei-a11y-control';
    root.append(button);
  }
  const label = text(english, labels.newNote);
  button.textContent = label;
  button.setAttribute('aria-label', label);

  let busy = false;
  button.onclick = async () => {
    if (busy) return;
    busy = true;
    try {
      await createNote();
    } catch (error) {
      console.warn('a11y New Note failed', error);
    } finally {
      busy = false;
    }
  };
  return {
    setEnglish(next) {
      english = next;
      root.setAttribute('aria-label', text(english, labels.region));
      const nextLabel = text(english, labels.newNote);
      button.textContent = nextLabel;
      button.setAttribute('aria-label', nextLabel);
    },
  };
}
