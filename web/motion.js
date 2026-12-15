(() => {
  'use strict';

  const d = document;
  const q = (selector, root = d) => root.querySelector(selector);
  const all = (selector, root = d) => [...root.querySelectorAll(selector)];
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
  const desktop = matchMedia('(min-width: 861px)');

  /* Les éléments restent visibles si les API d'observation ne sont pas disponibles. */
  const hasIntersectionObserver = 'IntersectionObserver' in window;
  if (hasIntersectionObserver && !reducedMotion.matches) {
    const revealObserver = new IntersectionObserver(entries => {
      entries.forEach(entry => {
        if (!entry.isIntersecting) return;
        entry.target.classList.add('in');
        revealObserver.unobserve(entry.target);
      });
    }, { threshold: 0.12 });
    all('.rv').forEach(element => revealObserver.observe(element));

    const pauseObserver = new IntersectionObserver(entries => {
      entries.forEach(entry => entry.target.classList.toggle('pz', !entry.isIntersecting));
    });
    ['.hero', '.stage'].forEach(selector => {
      const element = q(selector);
      if (element) pauseObserver.observe(element);
    });
  } else {
    all('.rv').forEach(element => element.classList.add('in'));
  }

  /* Menu mobile non modal : aucun piège de focus. */
  const header = q('header');
  const nav = q('.main-nav');
  const menuButton = q('.mb');
  const menuIcon = menuButton && q('.ms', menuButton);

  if (header && nav && menuButton && menuIcon) {
    const isOpen = () => nav.classList.contains('o');

    const setMenu = (shouldOpen, { returnFocus = false } = {}) => {
      const nextOpen = Boolean(shouldOpen) && !desktop.matches;
      if (!nextOpen && returnFocus) menuButton.focus({ preventScroll: true });
      nav.classList.toggle('o', nextOpen);
      nav.inert = !desktop.matches && !nextOpen;
      menuButton.setAttribute('aria-expanded', String(nextOpen));
      menuButton.setAttribute('aria-label', nextOpen ? 'Fermer le menu' : 'Ouvrir le menu');
      menuIcon.textContent = nextOpen ? 'close' : 'menu';
    };

    setMenu(false);

    menuButton.addEventListener('click', () => setMenu(!isOpen()));

    nav.addEventListener('click', event => {
      const link = event.target.closest('a');
      if (!link) return;
      setMenu(false, { returnFocus: true });
    });

    d.addEventListener('keydown', event => {
      if (event.key === 'Escape' && isOpen()) {
        event.preventDefault();
        setMenu(false, { returnFocus: true });
      }
    });

    d.addEventListener('pointerdown', event => {
      if (isOpen() && !header.contains(event.target)) setMenu(false);
    });

    header.addEventListener('focusout', event => {
      if (!isOpen()) return;
      if (event.relatedTarget && header.contains(event.relatedTarget)) return;

      /* relatedTarget peut être null : vérifier le focus après la fin du transfert. */
      queueMicrotask(() => {
        if (isOpen() && !header.contains(d.activeElement)) setMenu(false);
      });
    });

    const handleBreakpoint = () => setMenu(false);
    if (desktop.addEventListener) desktop.addEventListener('change', handleBreakpoint);
    else desktop.addListener(handleBreakpoint);
  }

  /* Navigation de section : le lien actif suit la section visible. */
  if (hasIntersectionObserver) {
    const sectionLinks = new Map(all('.main-nav a[href^="#"]').map(link => [link.hash.slice(1), link]));
    const sectionObserver = new IntersectionObserver(entries => {
      entries.forEach(entry => {
        const link = sectionLinks.get(entry.target.id);
        if (!link) return;
        if (entry.isIntersecting) {
          sectionLinks.forEach(item => item.removeAttribute('aria-current'));
          link.setAttribute('aria-current', 'location');
        } else if (link.getAttribute('aria-current') === 'location') {
          link.removeAttribute('aria-current');
        }
      });
    }, { rootMargin: '-45% 0px -50% 0px' });
    all('main section[id]').forEach(section => sectionObserver.observe(section));
  }

  /* Progression de lecture et animation du manifeste, dans un seul requestAnimationFrame. */
  const manifesto = q('.mani p:last-child');
  const progress = q('.pg');
  if (manifesto && progress) {
    manifesto.innerHTML = manifesto.textContent.trim().split(/\s+/)
      .map(word => `<span class="wd">${word}</span>`).join(' ');
    const words = all('.wd', manifesto);
    let visibleWords = 0;
    let frame = 0;

    const updateScrollEffects = () => {
      frame = 0;
      const rect = manifesto.getBoundingClientRect();
      const viewportHeight = window.innerHeight;
      const amount = Math.min(1, Math.max(0, (viewportHeight * 0.85 - rect.top) / (rect.height + viewportHeight * 0.3)));
      const target = Math.min(words.length, Math.ceil(amount * 1.1 * words.length));
      while (visibleWords < target) words[visibleWords++].classList.add('on');
      while (visibleWords > target) words[--visibleWords].classList.remove('on');

      const maxScroll = d.documentElement.scrollHeight - viewportHeight;
      progress.style.transform = `scaleX(${maxScroll > 0 ? window.scrollY / maxScroll : 0})`;
    };

    const requestUpdate = () => {
      if (!frame) frame = requestAnimationFrame(updateScrollEffects);
    };

    window.addEventListener('scroll', requestUpdate, { passive: true });
    window.addEventListener('resize', requestUpdate);
    updateScrollEffects();
  }

  /* Onglets : activation automatique au clavier, avec état ARIA synchronisé. */
  const tabs = all('[role="tab"]');
  if (tabs.length) {
    const selectTab = selectedTab => {
      tabs.forEach(tab => {
        const selected = tab === selectedTab;
        tab.setAttribute('aria-selected', String(selected));
        tab.tabIndex = selected ? 0 : -1;

        const panel = d.getElementById(tab.getAttribute('aria-controls'));
        if (panel) panel.hidden = !selected;

        const caption = d.getElementById(`cap-${tab.dataset.t || ''}`);
        if (caption) caption.hidden = !selected;
      });
    };

    tabs.forEach((tab, index) => {
      tab.addEventListener('click', () => selectTab(tab));
      tab.addEventListener('keydown', event => {
        let nextIndex;
        if (event.key === 'ArrowRight') nextIndex = (index + 1) % tabs.length;
        else if (event.key === 'ArrowLeft') nextIndex = (index - 1 + tabs.length) % tabs.length;
        else if (event.key === 'Home') nextIndex = 0;
        else if (event.key === 'End') nextIndex = tabs.length - 1;
        else return;

        event.preventDefault();
        tabs[nextIndex].focus();
        selectTab(tabs[nextIndex]);
      });
    });
  }

  /* Parallaxe réservée aux pointeurs précis ; aucun mouvement si réduit. */
  const hero = q('.hero');
  const seal = q('.disc');
  if (hero && seal && matchMedia('(hover: hover) and (pointer: fine)').matches) {
    let pointerFrame = 0;
    let pointerEvent;

    hero.addEventListener('pointermove', event => {
      if (reducedMotion.matches) return;
      pointerEvent = event;
      if (pointerFrame) return;
      pointerFrame = requestAnimationFrame(() => {
        pointerFrame = 0;
        const rect = hero.getBoundingClientRect();
        seal.style.setProperty('--px', `${((pointerEvent.clientX - rect.left) / rect.width - 0.5) * -28}px`);
        seal.style.setProperty('--py', `${((pointerEvent.clientY - rect.top) / rect.height - 0.5) * -28}px`);
      });
    }, { passive: true });

    hero.addEventListener('pointerleave', () => {
      seal.style.setProperty('--px', '0px');
      seal.style.setProperty('--py', '0px');
    });
  }

  /* La classe n'est ajoutée qu'une fois les améliorations progressives initialisées. */
  d.documentElement.classList.add('js');
})();
