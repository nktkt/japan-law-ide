import { useEffect } from 'react';

interface ShortcutHandlers {
  onCommandPalette: () => void;
  onGlobalSearch: () => void;
  onBack: () => void;
  onForward: () => void;
  onEscape: () => void;
  onToggleSidebar?: () => void;
  onToggleInspector?: () => void;
  onToggleAi?: () => void;
  onToggleSplit?: () => void;
  onToggleProblems?: () => void;
  onToggleZen?: () => void;
  onOpenShortcuts?: () => void;
}

export function useKeyboardShortcuts(handlers: ShortcutHandlers) {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const isMod = e.metaKey || e.ctrlKey;

      // Cmd/Ctrl + K or Cmd/Ctrl + P -> Command Palette
      if (isMod && !e.shiftKey && (e.key.toLowerCase() === 'k' || e.key.toLowerCase() === 'p')) {
        e.preventDefault();
        handlers.onCommandPalette();
        return;
      }

      // Cmd/Ctrl + Shift + F -> Global Search
      if (isMod && e.shiftKey && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        handlers.onGlobalSearch();
        return;
      }

      // Cmd/Ctrl + B -> Toggle Sidebar
      if (isMod && !e.shiftKey && e.key.toLowerCase() === 'b' && handlers.onToggleSidebar) {
        e.preventDefault();
        handlers.onToggleSidebar();
        return;
      }

      // Cmd/Ctrl + I -> Toggle AI Legal RAG Assistant
      if (isMod && !e.shiftKey && e.key.toLowerCase() === 'i' && handlers.onToggleAi) {
        e.preventDefault();
        handlers.onToggleAi();
        return;
      }

      // Cmd/Ctrl + J -> Toggle Bottom Problems Drawer
      if (isMod && !e.shiftKey && e.key.toLowerCase() === 'j' && handlers.onToggleProblems) {
        e.preventDefault();
        handlers.onToggleProblems();
        return;
      }

      // Cmd/Ctrl + \ -> Toggle Split View
      if (isMod && e.key === '\\' && handlers.onToggleSplit) {
        e.preventDefault();
        handlers.onToggleSplit();
        return;
      }

      // Cmd/Ctrl + Shift + Z -> Toggle Zen Reading Mode
      if (isMod && e.shiftKey && e.key.toLowerCase() === 'z' && handlers.onToggleZen) {
        e.preventDefault();
        handlers.onToggleZen();
        return;
      }

      // Cmd/Ctrl + / -> Keyboard Shortcuts Help
      if (isMod && e.key === '/' && handlers.onOpenShortcuts) {
        e.preventDefault();
        handlers.onOpenShortcuts();
        return;
      }

      // Alt + ArrowLeft / ArrowRight -> Nav history
      if (e.altKey && !isMod && e.key === 'ArrowLeft') {
        e.preventDefault();
        handlers.onBack();
        return;
      }
      if (e.altKey && !isMod && e.key === 'ArrowRight') {
        e.preventDefault();
        handlers.onForward();
        return;
      }

      // Escape
      if (e.key === 'Escape') {
        handlers.onEscape();
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handlers]);
}
