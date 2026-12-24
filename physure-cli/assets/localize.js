(() => {
  'use strict';

  const rawLang = (document.documentElement.getAttribute('lang') || 'en').toLowerCase();
  const lang = rawLang.split('-')[0];
  const supported = lang === 'es' || lang === 'fr' || lang === 'de';

  const SKIP_LABEL = {
    en: 'Skip to calculations',
    es: 'Ir a los cálculos',
    fr: 'Aller aux calculs',
    de: 'Zu den Berechnungen springen'
  };

  function ensureSkipLink() {
    if (!document.body || document.querySelector('.a11y-skip-link')) return;
    const target = document.getElementById('calculations');
    if (!target) return;
    const link = document.createElement('a');
    link.className = 'a11y-skip-link';
    link.href = '#calculations';
    link.textContent = SKIP_LABEL[supported ? lang : 'en'];
    link.addEventListener('click', () => {
      if (!target.hasAttribute('tabindex')) target.setAttribute('tabindex', '-1');
    });
    document.body.insertBefore(link, document.body.firstChild);
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', ensureSkipLink, { once: true });
  } else {
    ensureSkipLink();
  }

  if (!supported) return;

  // Compact exact dictionary: [es, fr, de]
  const LI = lang === 'es' ? 0 : lang === 'fr' ? 1 : 2;
  const DICT = {
    'Experiment': ['Experimento', 'Expérience', 'Experiment'],
    'Vary input': ['Variar entrada', 'Faire varier l’entrée', 'Eingabe variieren'],
    'Track result': ['Seguir resultado', 'Suivre le résultat', 'Ergebnis verfolgen'],
    'Pin scenario': ['Fijar escenario', 'Épingler le scénario', 'Szenario anheften'],
    'Restore pin': ['Restaurar fijado', 'Restaurer l’épingle', 'Anheftung wiederherstellen'],
    'Clear pin': ['Quitar fijado', 'Effacer l’épingle', 'Anheftung entfernen'],
    'Save inputs': ['Guardar entradas', 'Enregistrer les entrées', 'Eingaben speichern'],
    'Load inputs': ['Cargar entradas', 'Charger les entrées', 'Eingaben laden'],
    'Playback speed': ['Velocidad de reproducción', 'Vitesse de lecture', 'Wiedergabegeschwindigkeit'],
    'Play': ['Reproducir', 'Lecture', 'Abspielen'],
    'Pause': ['Pausar', 'Pause', 'Pause'],
    'Back one': ['Retroceder uno', 'Reculer d’un pas', 'Einen Schritt zurück'],
    'Step': ['Avanzar uno', 'Avancer d’un pas', 'Einen Schritt vor'],
    'Apply frame': ['Aplicar fotograma', 'Appliquer l’image', 'Frame anwenden'],
    'CSV': ['CSV', 'CSV', 'CSV'],
    'Reset inputs': ['Restablecer entradas', 'Réinitialiser les entrées', 'Eingaben zurücksetzen'],
    'Sweep': ['Barrido', 'Balayage', 'Sweep'],
    'Sensitivity': ['Sensibilidad', 'Sensibilité', 'Sensitivität'],
    'Monte Carlo': ['Monte Carlo', 'Monte-Carlo', 'Monte Carlo'],
    'Motion': ['Movimiento', 'Mouvement', 'Bewegung'],
    'Run record': ['Registro de ejecución', 'Journal d’exécution', 'Ausführungsprotokoll'],
    'Inspect sample': ['Inspeccionar muestra', 'Inspecter l’échantillon', 'Stichprobe prüfen'],
    'Annotate': ['Anotar', 'Annoter', 'Kommentieren'],
    'Remove': ['Eliminar', 'Supprimer', 'Entfernen'],
    'Reset': ['Restablecer', 'Réinitialiser', 'Zurücksetzen'],
    'Streamlines': ['Líneas de corriente', 'Lignes de courant', 'Stromlinien'],
    'PNG': ['PNG', 'PNG', 'PNG'],
    'Curve analysis': ['Análisis de curva', 'Analyse de courbe', 'Kurvenanalyse'],
    'Local slope sample': ['Muestra de pendiente local', 'Échantillon de pente locale', 'Lokale Steigungsprobe'],
    'Residual CSV': ['CSV de residuos', 'CSV des résidus', 'Residuen-CSV'],
    'Principal components and scatterplot matrix': [
      'Componentes principales y matriz de dispersión',
      'Composantes principales et matrice de nuages de points',
      'Hauptkomponenten und Streudiagramm-Matrix'
    ],
    'Highlight sample': ['Resaltar muestra', 'Surligner l’échantillon', 'Stichprobe hervorheben'],
    'Clear highlight': ['Quitar resaltado', 'Effacer le surlignage', 'Hervorhebung löschen'],
    'Scores CSV': ['CSV de puntuaciones', 'CSV des scores', 'Scores-CSV'],
    'Presentation mode': ['Modo presentación', 'Mode présentation', 'Präsentationsmodus'],
    'Derivation': ['Derivación', 'Dérivation', 'Herleitung'],
    'Dependency graph': ['Grafo de dependencias', 'Graphe de dépendances', 'Abhängigkeitsgraph'],
    'Studio': ['Estudio', 'Studio', 'Studio'],
    'Open visual analysis studio': [
      'Abrir estudio de análisis visual',
      'Ouvrir le studio d’analyse visuelle',
      'Visuelles Analysestudio öffnen'
    ],
    'Physure Visual Studio': ['Physure Visual Studio', 'Physure Visual Studio', 'Physure Visual Studio'],
    'Split: H': ['División: H', 'Division : H', 'Teilung: H'],
    'Split: V': ['División: V', 'Division : V', 'Teilung: V'],
    'Swap': ['Intercambiar', 'Échanger', 'Tauschen'],
    'Link: On': ['Enlace: Sí', 'Lien : Activé', 'Verknüpfung: Ein'],
    'Link: Off': ['Enlace: No', 'Lien : Désactivé', 'Verknüpfung: Aus'],
    'Rec WebM': ['Grabar WebM', 'Enreg. WebM', 'WebM aufn.'],
    'Close': ['Cerrar', 'Fermer', 'Schließen'],
    'Resize panes': ['Redimensionar paneles', 'Redimensionner les volets', 'Bereiche skalieren'],
    'Volumetric viewer': ['Visor volumétrico', 'Visionneuse volumétrique', 'Volumenansicht'],
    'Volumetric field': ['Campo volumétrico', 'Champ volumétrique', 'Volumenfeld'],
    'Interactive 3D volumetric render. Drag to orbit, wheel to zoom.': [
      'Render volumétrico 3D interactivo. Arrastra para orbitar, rueda para acercar.',
      'Rendu volumétrique 3D interactif. Glisser pour pivoter, molette pour zoomer.',
      'Interaktive 3D-Volumendarstellung. Ziehen zum Drehen, Mausrad zum Zoomen.'
    ],
    '2D cross-section heatmap of the volume': [
      'Mapa de calor de sección transversal 2D del volumen',
      'Carte thermique en coupe 2D du volume',
      '2D-Querschnitts-Heatmap des Volumens'
    ],
    'Reset view': ['Restablecer vista', 'Réinitialiser la vue', 'Ansicht zurücksetzen'],
    'Export CSV summary': ['Exportar resumen CSV', 'Exporter le résumé CSV', 'CSV-Zusammenfassung exportieren'],
    'Publication profile': ['Perfil de publicación', 'Profil de publication', 'Publikationsprofil'],
    'Key conclusions': ['Conclusiones clave', 'Conclusions clés', 'Wichtigste Schlussfolgerungen'],
    'Analysis details': ['Detalles del análisis', 'Détails de l’analyse', 'Analysedetails'],
    'Download Unsigned Certificate (JSON)': [
      'Descargar certificado sin firmar (JSON)',
      'Télécharger le certificat non signé (JSON)',
      'Unsigniertes Zertifikat herunterladen (JSON)'
    ]
  };

  // Buttons whose click handlers may inspect .textContent: keep .textContent intact, localize aria-label/title.
  const STATEFUL_BUTTONS = new Set(['Play', 'Pause', 'Split: H', 'Split: V', 'Link: On', 'Link: Off', 'Rec WebM']);

  const PATTERNS = [
    [/^Pinned → current\s+·\s+(.+)$/, [
      'Fijado → actual · $1',
      'Épinglé → actuel · $1',
      'Angeheftet → aktuell · $1'
    ]],
    [/^Apply (.+) · (.+) at (.+)$/, [
      'Aplicar $1 · $2 en $3',
      'Appliquer $1 · $2 à $3',
      '$1 anwenden · $2 bei $3'
    ]],
    [/^Review findings · (\d+)$/, [
      'Hallazgos de revisión · $1',
      'Résultats de revue · $1',
      'Prüfergebnisse · $1'
    ]],
    [/^Measurement uncertainty · (\d+)$/, [
      'Incertidumbre de medición · $1',
      'Incertitude de mesure · $1',
      'Messunsicherheit · $1'
    ]],
    [/^Group (\d+) · (\d+)$/, [
      'Grupo $1 · $2',
      'Groupe $1 · $2',
      'Gruppe $1 · $2'
    ]],
    [/^Crucible · No matching evidence$/, [
      'Crucible · Sin evidencia coincidente',
      'Crucible · Aucune preuve correspondante',
      'Crucible · Keine passenden Nachweise'
    ]],
    [/^Crucible · (\d+) \/ (\d+) engine cases passed$/, [
      'Crucible · $1 / $2 casos del motor aprobados',
      'Crucible · $1 / $2 cas moteur réussis',
      'Crucible · $1 / $2 Engine-Fälle bestanden'
    ]],
    [/^Slide (\d+) of (\d+)$/, [
      'Diapositiva $1 de $2',
      'Diapositive $1 sur $2',
      'Folie $1 von $2'
    ]],
    [/^Pane (\d+) curve$/, [
      'Curva del panel $1',
      'Courbe du volet $1',
      'Kurve Bereich $1'
    ]],
    [/^Plot pane (\d+)$/, [
      'Panel de gráfico $1',
      'Volet graphique $1',
      'Diagrammbereich $1'
    ]],
    [/^(.+) value$/, [
      'Valor de $1',
      'Valeur de $1',
      'Wert für $1'
    ]],
    [/^(.+) slider$/, [
      'Deslizador de $1',
      'Curseur de $1',
      'Schieberegler für $1'
    ]]
  ];

  function translateText(raw) {
    if (!raw) return null;
    const text = raw.trim();
    if (!text) return null;
    const exact = DICT[text];
    if (exact) return exact[LI];
    for (let i = 0; i < PATTERNS.length; i++) {
      const [re, tpl] = PATTERNS[i];
      if (re.test(text)) return text.replace(re, tpl[LI]);
    }
    return null;
  }

  const SKIP_TAGS = new Set(['SCRIPT', 'STYLE', 'PRE', 'CODE', 'SVG', 'MATH', 'TEMPLATE', 'NOSCRIPT']);

  function isExcluded(el) {
    if (!el || el.nodeType !== 1) return true;
    if (SKIP_TAGS.has(el.tagName)) return true;
    if (el.closest('pre, code, svg, math, .math, .katex, .MathJax, figure')) {
      // Allow plot-actions / details controls inside figures, but never SVG or figure captions/data
      if (!el.closest('.plot-actions, details, .figure-tools')) return true;
    }
    const nav = el.closest('nav');
    if (nav) {
      if (el.closest('.brand')) return true;
      const lastBtn = nav.querySelector('button:last-of-type');
      if (el === lastBtn && el.textContent.trim() !== 'Studio') return true;
      if (el.tagName === 'A') return true;
    }
    return false;
  }

  function isToolHeading(el) {
    if (el.tagName !== 'H2') return false;
    const text = el.textContent.trim();
    return text === 'Experiment' || text === 'Run record' || text === 'Volumetric field';
  }

  function localizeElement(el) {
    if (isExcluded(el)) return;

    const aria = el.getAttribute('aria-label');
    if (aria) {
      const tAria = translateText(aria);
      if (tAria && tAria !== aria) el.setAttribute('aria-label', tAria);
    }

    const ph = el.getAttribute('placeholder');
    if (ph) {
      const tPh = translateText(ph);
      if (tPh && tPh !== ph) el.setAttribute('placeholder', tPh);
    }

    const tag = el.tagName;
    if (tag === 'BUTTON' || tag === 'SUMMARY' || isToolHeading(el)) {
      if (el.childElementCount > 0) return;
      const raw = el.textContent.trim();
      if (!raw) return;
      const t = translateText(raw);
      if (!t || t === raw) return;
      if (tag === 'BUTTON' && STATEFUL_BUTTONS.has(raw)) {
        if (el.getAttribute('aria-label') !== t) el.setAttribute('aria-label', t);
        if (el.getAttribute('title') !== t) el.setAttribute('title', t);
      } else {
        el.textContent = t;
      }
    }
  }

  const QUERY = 'button, summary, h2, [aria-label], [placeholder]';
  let busy = false;
  let queued = new Set();
  let rafId = 0;

  function processRoot(root) {
    if (!root || root.nodeType !== 1) return;
    localizeElement(root);
    const nodes = root.querySelectorAll(QUERY);
    const limit = Math.min(nodes.length, 600);
    for (let i = 0; i < limit; i++) localizeElement(nodes[i]);
  }

  let observer = null;

  function flushQueue() {
    rafId = 0;
    if (busy) return;
    busy = true;
    try {
      const batch = Array.from(queued).slice(0, 64);
      queued.clear();
      for (let i = 0; i < batch.length; i++) {
        if (batch[i].isConnected) processRoot(batch[i]);
      }
    } finally {
      // ponytail: discards records queued by our own writes so they don't re-trigger; same-frame external edits are dropped too, fine for localization.
      if (observer) observer.takeRecords();
      busy = false;
    }
  }

  function schedule(node) {
    if (!node || node.nodeType !== 1 || queued.size >= 128) return;
    queued.add(node);
    if (!rafId) rafId = window.requestAnimationFrame(flushQueue);
  }

  function startObserver() {
    processRoot(document.body);
    observer = new MutationObserver((mutations) => {
      if (busy) return;
      for (let i = 0; i < mutations.length; i++) {
        const m = mutations[i];
        if (m.type === 'childList') {
          for (let j = 0; j < m.addedNodes.length; j++) {
            const n = m.addedNodes[j];
            if (n.nodeType === 1) schedule(n);
          }
        } else if (m.type === 'attributes' || m.type === 'characterData') {
          const target = m.type === 'characterData' ? m.target.parentElement : m.target;
          if (target && target.nodeType === 1) schedule(target);
        }
      }
    });

    const targets = [
      document.getElementById('lab'),
      document.getElementById('sequence'),
      document.body
    ].filter(Boolean);

    const observed = new Set();
    for (let i = 0; i < targets.length; i++) {
      const t = targets[i];
      if (observed.has(t)) continue;
      observed.add(t);
      observer.observe(t, {
        childList: true,
        subtree: t !== document.body,
        attributes: t !== document.body,
        ...(t !== document.body ? { attributeFilter: ['aria-label', 'placeholder'] } : {}),
        characterData: t !== document.body
      });
    }

    // Observe newly inserted dialogs/drawers/panels under body without full-document characterData churn
    observer.observe(document.body, { childList: true, subtree: false });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', startObserver, { once: true });
  } else {
    startObserver();
  }
})();
