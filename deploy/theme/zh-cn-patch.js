/**
 * Jellyfin KefinTweaks & Media Bar 轻量化中文界面补丁
 * 仅翻译明确匹配的 UI 控件文案（顶栏、分区标题、按钮、菜单、弹窗），不改动媒体库影片/剧集名称。
 */
(function () {
  'use strict';

  const EXACT_MAP = new Map([
    // 顶栏 & 导航
    ['Home', '首页'],
    ['Favorites', '收藏夹'],
    ['Watchlist', '待看清单'],
    ['Movies', '电影'],
    ['Shows', '电视节目'],
    ['TV Shows', '电视节目'],
    ['Music', '音乐'],
    ['Collections', '合集'],
    ['Playlists', '播放列表'],
    ['Discover', '发现'],
    ['Library', '媒体库'],

    // 首页分区标题
    ['My Media', '我的媒体'],
    ['Continue Watching', '继续观看'],
    ['Next Up', '接下来'],
    ['Live TV', '直播电视'],
    ['Latest Movies', '最新电影'],
    ['Latest Shows', '最新剧集'],
    ['Latest TV Shows', '最新剧集'],
    ['Latest Episodes', '最新剧集'],
    ['Latest Music', '最新音乐'],
    ['Latest Media', '最新媒体'],
    ['Recently Added', '最近添加'],
    ['Recently Added Movies', '最近添加的电影'],
    ['Recently Added Shows', '最近添加的剧集'],
    ['Recently Released', '近期上映'],
    ['Recently Watched', '最近看过'],
    ['Recently Played', '最近播放'],
    ['Top Rated', '高分佳作'],
    ['Top Rated Movies', '高分电影'],
    ['Top Rated Shows', '高分剧集'],
    ['Popular', '热门内容'],
    ['Trending', '正在流行'],
    ['Featured', '精选推荐'],
    ['Spotlight', '焦点推荐'],
    ['Pinned', '置顶推荐'],
    ['Seasonal', '应季推荐'],
    ['Watch Again', '重温经典'],
    ['Your Watchlist', '我的待看清单'],
    ['Watchlist Movies', '待看电影'],
    ['Watchlist Shows', '待看剧集'],
    ['Random Movies', '随机电影'],
    ['Random Shows', '随机剧集'],

    // 直播电视快捷按钮
    ['Programs', '节目单'],
    ['Guide', '节目指南'],
    ['Channels', '频道'],
    ['Recordings', '录制'],
    ['Schedule', '录制计划'],
    ['Series', '系列节目'],
    ['On Now', '正在播出'],

    // KefinTweaks 追剧/历史/统计/设置页
    ['Series Progress', '追剧进度'],
    ['Movie History', '观影记录'],
    ['Watch History', '观影记录'],
    ['Statistics', '观影统计'],
    ['User Statistics', '观影统计'],
    ['Export / Import', '导出 / 导入'],
    ['Export/Import', '导出 / 导入'],
    ['KefinTweaks', 'KefinTweaks 增强'],
    ['KefinTweaks Configuration', 'KefinTweaks 设置'],
    ['KefinTweaks Settings', 'KefinTweaks 设置'],
    ['Home Screen', '首页布局'],
    ['Home Screen Configuration', '首页布局设置'],
    ['Enhanced Search', '增强搜索'],
    ['Subtitle Search', '字幕搜索'],
    ['Search Subtitles', '搜索字幕'],
    ['Add to Watchlist', '加入待看'],
    ['Remove from Watchlist', '移出待看'],
    ['In Watchlist', '已在待看'],
    ['Remove from Continue Watching', '从继续观看中移除'],
    ['Mark as Played', '标记为已看'],
    ['Mark as Unplayed', '标记为未看'],
    ['Mark Played', '标记已看'],
    ['Mark Unplayed', '标记未看'],

    // 通用交互 & 幻条按钮
    ['FEATURED', '精选推荐'],
    ['RATED', '分级'],
    ['RATING', '评分'],
    ['YEAR', '年份'],
    ['SEASONS', '季数'],
    ['SEASON', '季'],
    ['GENRES', '类型'],
    ['RUNTIME', '时长'],
    ['Play', '播放'],
    ['Resume', '继续播放'],
    ['More Info', '查看详情'],
    ['Details', '详情'],
    ['Info', '详情'],
    ['Shuffle', '随机播放'],
    ['Refresh', '刷新'],
    ['Settings', '设置'],
    ['Configure', '配置'],
    ['Save', '保存'],
    ['Cancel', '取消'],
    ['Close', '关闭'],
    ['Reset', '重置'],
    ['Apply', '应用'],
    ['Delete', '删除'],
    ['Edit', '编辑'],
    ['Add', '添加'],
    ['All', '全部'],
    ['Filter', '筛选'],
    ['Sort', '排序'],
    ['Sort by', '排序方式'],
    ['Loading...', '加载中...'],
    ['No items found', '暂无内容'],
    ['View All', '查看全部'],
    ['See All', '查看全部'],
    ['Show More', '展开更多'],
    ['Show Less', '收起'],

    // 剧集 / 电影详情页 & 分集选季
    ['Select Season', '选择季'],
    ['All Seasons', '全部季'],
    ['Specials', '特别篇'],
    ['Episodes', '剧集列表'],
    ['Seasons', '季列表'],
    ['Cast & Crew', '演职员'],
    ['More Like This', '猜你喜欢'],
    ['Included in', '所属合集'],
    ['In Collections', '所属合集'],
    ['Trailers', '预告片'],
    ['Extras', '花絮与特典'],
    ['Watched', '已看'],
    ['Unwatched', '未看'],
    ['Unplayed', '未播放'],
    ['List View', '列表视图'],
    ['Grid View', '网格视图'],
    ['Row View', '横排视图']
  ]);

  // 动态模板标题（如 "Because you watched XXX" / "Latest in XXX" / "Season X"）
  const PATTERN_RULES = [
    [/^(\d+)\s+Seasons?$/i, '$1 季'],
    [/^(\d+)\s+Episodes?$/i, '$1 集'],
    [/^Season (\d+)$/i, '第 $1 季'],
    [/^Episode (\d+)$/i, '第 $1 集'],
    [/^Ends at (.+)$/i, '预计看完 $1'],
    [/^Latest in (.+)$/i, '最新：$1'],
    [/^Latest (.+)$/i, '最新 $1'],
    [/^Recently Added in (.+)$/i, '最近添加：$1'],
    [/^Starring (.+?) because you recently watched (.+)$/i, '因最近看过《$2》推荐 $1 主演'],
    [/^Directed by (.+?) because you recently watched (.+)$/i, '因最近看过《$2》推荐 $1 执导'],
    [/^Written by (.+?) because you recently watched (.+)$/i, '因最近看过《$2》推荐 $1 编剧'],
    [/^Because you recently watched (.+)$/i, '因为你最近看过《$1》'],
    [/^Because you watched (.+)$/i, '因为你看过《$1》'],
    [/^Because you liked (.+)$/i, '因为你喜欢《$1》'],
    [/^Starring (.+)$/i, '$1 主演'],
    [/^Directed by (.+)$/i, '$1 执导'],
    [/^Written by (.+)$/i, '$1 编剧'],
    [/^Shows from (.+)$/i, '来自 $1 的剧集'],
    [/^Movies from (.+)$/i, '来自 $1 的电影'],
    [/^(.+?) Movies$/i, '$1 电影'],
    [/^(.+?) Shows$/i, '$1 剧集']
  ];

  // 仅针对 UI 框架元素进行翻译，避开 .cardText（影片名）等用户内容节点
  const UI_SELECTOR = [
    '.sectionTitle',
    '.sectionTitle-cards',
    '.sectionTitleContainer h2',
    '.sectionTitleContainer a',
    '.sectionTitleContainer span',
    '.skinHeader a',
    '.skinHeader button',
    '.skinHeader span',
    '.emby-tab-button',
    '.emby-tab-button span',
    '.headerTabs a',
    '.headerTabs button',
    '.headerTabs span',
    '.headerButton',
    '.navMenuOptionText',
    '.liveTvCard',
    '.liveTvCard *',
    '.homeLibraryButton',
    '.homeLibraryButton *',
    '.homeLibraryText',
    '.emby-button',
    '.emby-button span',
    '.button-flat',
    '.button-flat span',
    '.raised',
    '.raised span',
    '.detailButton',
    '.listItemBodyText',
    '.actionSheetMenuItem',
    '.dialogHeaderTitle',
    '.dialogHeader h2',
    '.kefin-modal h2',
    '.kefin-modal h3',
    '.kefin-modal button',
    '.kefin-modal label',
    '#slides-container button',
    '#slides-container button span',
    '#slides-container a',
    '#slides-container .featured-content',
    '#slides-container .spec-label',
    '.more-info-button',
    '.play-button',
    '.detail-button',
    '.series-episodes-mount label',
    '.series-episodes-mount option',
    '.series-episodes-mount span',
    '.series-episodes-mount button',
    '.itemMiscInfo',
    '.itemMiscInfo *',
    '.kefin-breadcrumbs a',
    '.kefin-breadcrumbs span'
  ].join(',');

  function translateText(raw) {
    if (!raw) return null;
    const trimmed = raw.trim();
    if (!trimmed) return null;

    if (EXACT_MAP.has(trimmed)) {
      return raw.replace(trimmed, EXACT_MAP.get(trimmed));
    }

    for (let i = 0; i < PATTERN_RULES.length; i++) {
      const [re, repl] = PATTERN_RULES[i];
      if (re.test(trimmed)) {
        return raw.replace(trimmed, trimmed.replace(re, repl));
      }
    }
    return null;
  }

  function translateElement(el) {
    if (!el || el.nodeType !== 1) return;
    // 跳过显式媒体卡片标题，防止误翻影片名（如 "Untitled"）
    if (el.closest && el.closest('.cardText, .itemName')) return;

    // 翻译直接子文本节点，保留内部图标 <i>/<svg>/<span> 不被破坏
    for (let i = 0; i < el.childNodes.length; i++) {
      const node = el.childNodes[i];
      if (node.nodeType === 3) {
        const next = translateText(node.nodeValue);
        if (next && next !== node.nodeValue) {
          node.nodeValue = next;
        }
      }
    }

    // 同步翻译 title / aria-label 提示
    for (const attr of ['title', 'aria-label']) {
      const val = el.getAttribute && el.getAttribute(attr);
      if (val) {
        const next = translateText(val);
        if (next && next !== val) el.setAttribute(attr, next);
      }
    }
  }

  function scanRoot(root) {
    if (!root || root.nodeType !== 1) return;
    if (root.matches && root.matches(UI_SELECTOR)) {
      translateElement(root);
    }
    const nodes = root.querySelectorAll ? root.querySelectorAll(UI_SELECTOR) : [];
    for (let i = 0; i < nodes.length; i++) {
      translateElement(nodes[i]);
    }
  }

  let scheduled = false;
  const pendingRoots = new Set();

  function flush() {
    scheduled = false;
    pendingRoots.forEach((r) => scanRoot(r));
    pendingRoots.clear();
    enrichEpisodeOverviews();
    syncActiveSeasonCard();
    initSeasonVersionSelector();
  }

  // ---- 点击「季」海报直接原地切换下方选集（不跳转页面） ----
  function getActiveDetailPage() {
    return document.querySelector('#itemDetailPage:not(.hide), .itemDetailPage:not(.hide)');
  }

  function normalizeSeasonLabel(str) {
    return (str || '').trim().toLowerCase().replace(/\s+/g, '');
  }

  function syncActiveSeasonCard(explicitCard) {
    const page = getActiveDetailPage();
    if (!page) return;
    const container = page.querySelector('#listChildrenCollapsible');
    const mount = page.querySelector('.series-episodes-mount');
    if (!container || !mount) return;

    const cards = Array.from(container.querySelectorAll('.card[data-type="Season"]'));
    if (!cards.length) return;

    if (explicitCard) {
      cards.forEach((c) => c.classList.toggle('dsh-season-active', c === explicitCard));
      return;
    }

    const titleEl = mount.querySelector('.sectionTitle');
    const activeTitle = normalizeSeasonLabel(titleEl ? titleEl.textContent : '');
    if (!activeTitle) return;

    let matched = cards.find((c) => {
      const txt = normalizeSeasonLabel(c.querySelector('.cardText')?.textContent || c.getAttribute('data-name') || '');
      return txt && (txt === activeTitle || (activeTitle === '特别篇' && txt === 'specials') || (activeTitle === 'specials' && txt === '特别篇'));
    });
    if (matched) {
      cards.forEach((c) => c.classList.toggle('dsh-season-active', c === matched));
    }
  }

  // ---- 首页/推荐里的单集卡片点进详情时，统一跳到所属剧集的左右分栏详情页 ----
  const epSeriesIdCache = new Map();

  function initUnifiedSeriesDetailRedirect() {
    document.addEventListener(
      'click',
      async (e) => {
        // 放行播放键、标记已看、收藏、三点菜单等快捷操作
        if (e.target.closest('.cardOverlayButton, .itemAction[data-action="play"], .itemAction[data-action="resume"], .itemAction[data-action="menu"], .btnPlaystate, .btnUserRating, button')) {
          return;
        }
        // 已在详情页选集区里的单集卡片不拦截（让用户可正常点单集）
        if (e.target.closest('#itemDetailPage, .itemDetailPage')) return;

        const card = e.target && e.target.closest ? e.target.closest('.card[data-type="Episode"]') : null;
        if (!card) return;

        const epId = card.getAttribute('data-id');
        if (!epId || !window.ApiClient) return;

        e.preventDefault();
        e.stopPropagation();
        e.stopImmediatePropagation();

        try {
          let seriesId = card.getAttribute('data-series-id') || card.getAttribute('data-seriesid') || epSeriesIdCache.get(epId);
          if (!seriesId) {
            const userId = typeof ApiClient.getCurrentUserId === 'function' ? ApiClient.getCurrentUserId() : null;
            if (userId) {
              const item = await ApiClient.getItem(userId, epId);
              seriesId = item && item.SeriesId;
              if (seriesId) epSeriesIdCache.set(epId, seriesId);
            }
          }
          const serverId = typeof ApiClient.serverId === 'function' ? ApiClient.serverId() : '';
          const targetId = seriesId || epId;
          const url = `details?id=${encodeURIComponent(targetId)}${serverId ? `&serverId=${encodeURIComponent(serverId)}` : ''}`;
          if (window.Emby?.Page?.show) {
            window.Emby.Page.show(url);
          } else {
            window.location.hash = `#/${url}`;
          }
        } catch (err) {
          window.location.hash = `#/details?id=${encodeURIComponent(epId)}`;
        }
      },
      true
    );
  }

  function initSeasonInlineSwitch() {
    document.addEventListener(
      'click',
      (e) => {
        const page = getActiveDetailPage();
        if (!page) return;
        const card = e.target && e.target.closest
          ? e.target.closest('#listChildrenCollapsible .card[data-type="Season"]')
          : null;
        if (!card || !page.contains(card)) return;

        // 放行卡片角落的快捷操作按钮（播放/标记已看/收藏/三点菜单）
        if (e.target.closest('.cardOverlayButton, .itemAction[data-action="menu"], .itemAction[data-action="play"], .btnPlaystate, .btnUserRating')) {
          return;
        }

        const mount = page.querySelector('.series-episodes-mount');
        const pickerBtn = mount ? mount.querySelector('.multi-query-picker-button') : null;
        if (!mount || !pickerBtn) return;

        e.preventDefault();
        e.stopPropagation();
        e.stopImmediatePropagation();

        const container = card.closest('#listChildrenCollapsible');
        const seasonCards = Array.from(container.querySelectorAll('.card[data-type="Season"]'));
        const cardIndex = seasonCards.indexOf(card);
        const cardName = normalizeSeasonLabel(card.querySelector('.cardText')?.textContent || card.getAttribute('data-name') || '');

        document.body.classList.add('dsh-silent-switch');
        try {
          pickerBtn.click();
          const popover = document.querySelector('.multiQueryPopover');
          if (popover) {
            const options = Array.from(popover.querySelectorAll('button, [role="option"], .emby-button, .listItem'));
            let target = options.find((opt) => {
              const t = normalizeSeasonLabel(opt.textContent);
              return t && (t === cardName || (cardName === '特别篇' && t === 'specials') || (cardName === 'specials' && t === '特别篇'));
            });
            if (!target && cardIndex >= 0 && cardIndex < options.length) {
              target = options[cardIndex];
            }
            if (target) {
              target.click();
              syncActiveSeasonCard(card);
            } else if (window.ModalSystem?.close) {
              window.ModalSystem.close('kefin-multi-query-picker');
            }
          }
        } finally {
          setTimeout(() => document.body.classList.remove('dsh-silent-switch'), 60);
        }
      },
      true
    );
  }

  // ---- 为 KefinTweaks 选集卡片批量补全每集简介注释（本地接口 + 内存缓存） ----
  const epOverviewCache = new Map();
  let epFetching = false;

  async function enrichEpisodeOverviews() {
    if (epFetching) return;
    const page = getActiveDetailPage();
    const mount = page ? page.querySelector('.series-episodes-mount') : null;
    if (!mount || !window.ApiClient) return;

    const cards = Array.from(mount.querySelectorAll('.card[data-id]')).filter(
      (c) => !c.querySelector('.dsh-ep-overview')
    );
    if (!cards.length) return;

    const missingIds = [];
    for (const card of cards) {
      const id = card.getAttribute('data-id');
      if (id && !epOverviewCache.has(id)) missingIds.push(id);
    }

    if (missingIds.length) {
      epFetching = true;
      try {
        const userId = typeof ApiClient.getCurrentUserId === 'function' ? ApiClient.getCurrentUserId() : null;
        if (userId) {
          const url = ApiClient.getUrl(`Users/${userId}/Items`, {
            Ids: missingIds.join(','),
            Fields: 'Overview'
          });
          const res = await ApiClient.getJSON(url);
          const items = (res && res.Items) || [];
          for (const it of items) {
            epOverviewCache.set(it.Id, (it.Overview || '').trim());
          }
          for (const id of missingIds) {
            if (!epOverviewCache.has(id)) epOverviewCache.set(id, '');
          }
        }
      } catch (e) {
        // 静默忽略，不影响原生选集功能
      } finally {
        epFetching = false;
      }
    }

    for (const card of cards) {
      // 详情页选集卡片：去掉重复的作品名，直接把下方集名提上来作为主标题
      promoteEpisodeTitle(card);
      if (card.querySelector('.dsh-ep-overview')) continue;
      const id = card.getAttribute('data-id');
      const text = id ? epOverviewCache.get(id) : '';
      const box = card.querySelector('.cardBox') || card;
      const div = document.createElement('div');
      div.className = 'dsh-ep-overview';
      if (text) {
        div.textContent = text;
        div.title = text;
      } else {
        div.style.display = 'none';
      }
      box.appendChild(div);
    }
  }

  function promoteEpisodeTitle(card) {
    if (!card || card.getAttribute('data-dsh-ep-promoted') === '1') return;
    const firstRow = card.querySelector('.cardText-first');
    const secRows = Array.from(card.querySelectorAll('.cardText-secondary'));
    if (!firstRow || !secRows.length) return;

    const epLink = secRows.map((r) => r.querySelector('a[data-type="Episode"], a')).find(Boolean);
    if (!epLink) return;

    const seriesTitle = (firstRow.textContent || '').trim();
    let epText = (epLink.textContent || '').trim();
    if (!epText) return;

    // 如果集名里把作品名+季集号又重复了一遍（例如 "S10:E1 - 蜡笔小新 S10E01 让人心动的妈妈哦"），清掉中间重复片段
    if (seriesTitle) {
      const m = epText.match(/^(S\d+:E\d+)\s*[-–—·:]\s*(.+)$/i);
      if (m) {
        let rest = m[2].trim();
        if (rest.startsWith(seriesTitle)) {
          rest = rest.slice(seriesTitle.length).trim();
        }
        rest = rest.replace(/^S\d+E\d+\s*[-–—·:]?\s*/i, '').trim();
        if (rest) epText = `${m[1]} · ${rest}`;
      }
    }

    epLink.textContent = epText;
    epLink.title = epText;

    const bdi = firstRow.querySelector('bdi') || firstRow;
    bdi.innerHTML = '';
    bdi.appendChild(epLink);

    const secRow = epLink.closest('.cardText-secondary');
    if (secRow) secRow.remove();
    // 清理可能变成空的 secondary 行
    secRows.forEach((r) => {
      if (r.parentNode && !r.textContent.trim()) r.remove();
    });

    card.setAttribute('data-dsh-ep-promoted', '1');
  }

  // ---- 单季详情页：片源版本（字幕组 / 压制组）选择器 ----
  let seasonVerBusy = false;

  function extractVersionLabel(ms) {
    // 优先用完整路径解析（若为 .strm 内的 http 流地址，解码 ?name= / ?path= 参数提取原始文件名）
    const candidates = [ms && ms.Path, ms && ms.Name].filter(Boolean);
    for (const raw of candidates) {
      let decoded = String(raw).trim();
      if (/^https?:\/\//i.test(decoded)) {
        try {
          const u = new URL(decoded);
          decoded = u.searchParams.get('name') || u.searchParams.get('path') || decodeURIComponent(u.pathname);
        } catch (e) {
          try { decoded = decodeURIComponent(decoded); } catch (e2) {}
        }
      }
      const base = decoded.split(/[\\/]/).pop().split('?')[0].replace(/\.(mkv|mp4|avi|ts|m2ts|mov|flv|wmv|strm)$/i, '');
      const dashIdx = base.lastIndexOf(' - ');
      if (dashIdx !== -1 && base.slice(dashIdx + 3).trim()) {
        return base.slice(dashIdx + 3).trim().slice(0, 44);
      }
      const bracket = base.match(/^\[([^\]]+)\]/);
      if (bracket && bracket[1]) return bracket[1].trim().slice(0, 44);
    }
    const fallback = (ms && ms.Name) ? String(ms.Name).trim().slice(0, 44) : '';
    return fallback || '默认版本';
  }

  function applySeasonVersionSelection(page, epSourcesMap, selectedVer) {
    const pills = page.querySelectorAll('.dsh-ver-pill');
    pills.forEach((p) => p.classList.toggle('active', p.getAttribute('data-ver') === selectedVer));

    const container = page.querySelector('#listChildrenCollapsible, #childrenCollapsible');
    if (!container) return;

    for (const [origId, sources] of epSourcesMap.entries()) {
      let targetId = origId;
      let missing = false;
      let matchedLabel = '';

      if (selectedVer && selectedVer !== '__ALL__') {
        const hit = sources.find((s) => s.label === selectedVer);
        if (hit && hit.id) {
          targetId = hit.id;
          matchedLabel = hit.label;
        } else {
          missing = true;
        }
      }

      const hosts = Array.from(container.querySelectorAll(`[data-dsh-orig-id="${origId}"], [data-id="${origId}"]`))
        .map((el) => el.closest('.listItem, .card') || el)
        .filter((el, idx, arr) => arr.indexOf(el) === idx);

      hosts.forEach((row) => {
        if (!row.getAttribute('data-dsh-orig-id')) row.setAttribute('data-dsh-orig-id', origId);
        row.classList.toggle('dsh-ver-missing', missing);
        if (row.hasAttribute('data-id')) row.setAttribute('data-id', targetId);
        row.querySelectorAll('[data-id]').forEach((el) => {
          if (!el.getAttribute('data-dsh-orig-id')) el.setAttribute('data-dsh-orig-id', el.getAttribute('data-id'));
          el.setAttribute('data-id', targetId);
        });

        const oldBadge = row.querySelector('.dsh-ep-ver-badge');
        if (oldBadge) oldBadge.remove();
        if (matchedLabel) {
          const titleEl = row.querySelector('.listItemBodyText:not(.secondary), .cardText:not(.cardText-secondary)');
          if (titleEl) {
            const badge = document.createElement('span');
            badge.className = 'dsh-ep-ver-badge';
            badge.textContent = matchedLabel;
            titleEl.appendChild(badge);
          }
        }
      });
    }
  }

  let lastSeasonVerId = '';

  async function initSeasonVersionSelector() {
    if (seasonVerBusy) return;
    const page = getActiveDetailPage();
    if (!page || !window.ApiClient) return;

    // 仅在单季页（无 .series-episodes-mount 的剧集页）检查
    if (page.querySelector('.series-episodes-mount')) return;

    const m = (window.location.hash || '').match(/[?&]id=([a-f0-9-]+)/i);
    const pageId = m ? m[1] : '';
    if (!pageId) return;

    const existing = page.querySelector('.dsh-season-versions');
    if (existing && existing.getAttribute('data-sig') === pageId) return;
    if (lastSeasonVerId === pageId && !existing) return;

    seasonVerBusy = true;
    try {
      const userId = typeof ApiClient.getCurrentUserId === 'function' ? ApiClient.getCurrentUserId() : null;
      if (!userId) return;

      const seasonItem = await ApiClient.getItem(userId, pageId);
      lastSeasonVerId = pageId;
      if (!seasonItem || seasonItem.Type !== 'Season' || !seasonItem.SeriesId) {
        if (existing) existing.remove();
        return;
      }

      const url = ApiClient.getUrl(`Shows/${seasonItem.SeriesId}/Episodes`, {
        seasonId: seasonItem.Id,
        userId: userId,
        fields: 'MediaSources,MediaSourceCount'
      });
      const res = await ApiClient.getJSON(url);
      let items = (res && res.Items) || [];

      if (!items.length) {
        if (existing) existing.remove();
        return;
      }

      // 若列表未展开全部合并版本，并行补调单集接口获取完整 MediaSources
      const needExpand = items.filter((it) => (it.MediaSourceCount || 0) > 1 && (it.MediaSources || []).length < it.MediaSourceCount);
      if (needExpand.length) {
        const expanded = await Promise.all(
          needExpand.map((it) => ApiClient.getItem(userId, it.Id).catch(() => it))
        );
        const byId = new Map(expanded.map((x) => [x.Id, x]));
        items = items.map((it) => byId.get(it.Id) || it);
      }

      const epSourcesMap = new Map();
      const versionCounts = new Map();

      for (const it of items) {
        const list = [];
        const seen = new Set();
        for (const ms of it.MediaSources || []) {
          const label = extractVersionLabel(ms);
          if (seen.has(label)) continue;
          seen.add(label);
          list.push({ id: ms.Id || it.Id, label });
          versionCounts.set(label, (versionCounts.get(label) || 0) + 1);
        }
        epSourcesMap.set(it.Id, list);
      }

      console.debug('[DSH-SeasonVersions]', pageId, 'episodes:', items.length, 'versions:', Array.from(versionCounts.entries()));

      if (existing) existing.remove();
      if (versionCounts.size <= 1) return;

      const sortedVersions = Array.from(versionCounts.entries()).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
      const storageKey = 'dsh_season_ver_' + pageId;
      const savedVer = localStorage.getItem(storageKey) || '__ALL__';
      const initialVer = savedVer !== '__ALL__' && versionCounts.has(savedVer) ? savedVer : '__ALL__';

      const panel = document.createElement('div');
      panel.className = 'dsh-season-versions';
      panel.setAttribute('data-sig', pageId);

      const title = document.createElement('div');
      title.className = 'dsh-season-versions-title';
      title.textContent = '片源版本';
      panel.appendChild(title);

      const btnList = document.createElement('div');
      btnList.className = 'dsh-season-versions-list';

      const makeBtn = (verKey, label, countText) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'dsh-ver-pill';
        b.setAttribute('data-ver', verKey);
        b.textContent = label;
        if (countText) {
          const c = document.createElement('span');
          c.className = 'dsh-ver-count';
          c.textContent = countText;
          b.appendChild(c);
        }
        b.addEventListener('click', () => {
          localStorage.setItem(storageKey, verKey);
          applySeasonVersionSelection(page, epSourcesMap, verKey);
        });
        return b;
      };

      btnList.appendChild(makeBtn('__ALL__', '默认合并', ''));
      for (const [label, count] of sortedVersions) {
        btnList.appendChild(makeBtn(label, label, `${count}集`));
      }
      panel.appendChild(btnList);

      const anchor = page.querySelector('.detailRibbon') || page.querySelector('.detailSectionContent');
      if (anchor && anchor.parentNode) {
        anchor.parentNode.insertBefore(panel, anchor.nextSibling);
      }

      // 单季页把演职人员移入左栏下部（紧跟在简介/详情元信息下方）
      const castSec = page.querySelector('#castCollapsible');
      const detailsGroup = page.querySelector('.itemDetailsGroup') || page.querySelector('.detailSectionContent');
      if (castSec && detailsGroup && detailsGroup.parentNode && !castSec.classList.contains('dsh-left-cast')) {
        castSec.classList.add('dsh-left-cast');
        detailsGroup.parentNode.insertBefore(castSec, detailsGroup.nextSibling);
      }

      applySeasonVersionSelection(page, epSourcesMap, initialVer);
    } catch (e) {
      // 静默忽略
    } finally {
      seasonVerBusy = false;
    }
  }

  function scheduleScan(root) {
    pendingRoots.add(root || document.body);
    if (!scheduled) {
      scheduled = true;
      requestAnimationFrame(flush);
    }
  }

  function init() {
    if (!document.body) {
      document.addEventListener('DOMContentLoaded', init, { once: true });
      return;
    }
    initUnifiedSeriesDetailRedirect();
    initSeasonInlineSwitch();
    window.addEventListener('hashchange', () => {
      lastSeasonVerId = '';
      setTimeout(() => scheduleScan(document.body), 120);
    });
    scanRoot(document.body);

    const observer = new MutationObserver((mutations) => {
      for (let i = 0; i < mutations.length; i++) {
        const m = mutations[i];
        if (m.type === 'childList') {
          for (let j = 0; j < m.addedNodes.length; j++) {
            const n = m.addedNodes[j];
            if (n.nodeType === 1) scheduleScan(n);
          }
        } else if (m.type === 'characterData' && m.target && m.target.parentElement) {
          scheduleScan(m.target.parentElement);
        }
      }
    });

    observer.observe(document.body, {
      childList: true,
      subtree: true,
      characterData: true
    });
  }

  init();
})();
