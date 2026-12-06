
export function createDiagramFrame(html, receive) {
    const frame = document.createElement('iframe');
    frame.setAttribute('sandbox','allow-scripts');
    frame.setAttribute('aria-hidden','true');
    frame.tabIndex = -1;
    frame.style.cssText = 'position:fixed;left:-10000px;width:1200px;height:800px;pointer-events:none;border:0';
    const reader = event => {
        if (event.source === frame.contentWindow && typeof event.data === 'string') receive(event.data);
    };
    window.addEventListener('message',reader);
    frame.srcdoc = html;
    document.body.appendChild(frame);
    return {frame, reader};
}
export function renderDiagram(handle,id,source,dark) {
    handle.frame.contentWindow.postMessage([id,source,dark], '*');
}
export function removeDiagramFrame(handle) {
    window.removeEventListener('message',handle.reader);
    handle.frame.remove();
}
