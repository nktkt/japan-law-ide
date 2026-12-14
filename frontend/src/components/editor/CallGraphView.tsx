import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Columns2,
  FileCode2,
  Landmark,
  Loader2,
  Maximize2,
  Network,
  Sparkles,
  X,
  Zap,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  ArticleGraphResponse,
  GraphEdge,
  GraphNode,
  GraphNodeType,
  NavLocation,
  RefSpan,
} from '../../types/api';
import { HoverPopover, type ActiveHoverState } from './HoverPopover';

interface CallGraphViewProps {
  lawPath: string;
  file: string;
  onOpenArticle: (loc: NavLocation, targetPane?: 'current' | 'side') => void;
}

interface LayoutNode {
  node: GraphNode;
  x: number;
  y: number;
  w: number;
  h: number;
  cx: number;
  cy: number;
  column: 'left' | 'center' | 'right';
}

interface SectionDivider {
  column: 'left' | 'right';
  x: number;
  y: number;
  w: number;
  label: string;
  accent: string;
}

const NODE_W = 264;
const NODE_H = 58;
const NODE_GAP = 12;
const CENTER_W = 304;
const CENTER_H = 136;
const LEFT_X = 44;
const CENTER_X = 448;
const RIGHT_X = 892;
const TOP_PAD = 56;
const BOTTOM_PAD = 48;
const SECTION_HEADER_H = 26;

function truncateLabel(text: string, maxChars: number): string {
  const chars = Array.from(text || '');
  if (chars.length <= maxChars) return text || '';
  return chars.slice(0, maxChars - 1).join('') + '…';
}

function getNodeAccent(type: GraphNodeType): {
  stroke: string;
  stripe: string;
  badgeBg: string;
  badgeText: string;
  label: string;
} {
  switch (type) {
    case 'center':
      return {
        stroke: 'var(--accent-primary)',
        stripe: 'var(--accent-primary)',
        badgeBg: 'var(--accent-ref-bg)',
        badgeText: 'var(--accent-primary)',
        label: '対象条文',
      };
    case 'incoming_same':
      return {
        stroke: 'var(--accent-ref)',
        stripe: 'var(--accent-ref)',
        badgeBg: 'var(--accent-ref-bg)',
        badgeText: 'var(--accent-ref)',
        label: '同一法・被参照',
      };
    case 'incoming_cross':
      return {
        stroke: 'var(--accent-junyo)',
        stripe: 'var(--accent-junyo)',
        badgeBg: 'var(--accent-junyo-bg)',
        badgeText: 'var(--accent-junyo)',
        label: '他法令・被参照',
      };
    case 'outgoing_same':
      return {
        stroke: 'var(--accent-ref)',
        stripe: 'var(--accent-ref)',
        badgeBg: 'var(--accent-ref-bg)',
        badgeText: 'var(--accent-ref)',
        label: '同一法・参照先',
      };
    case 'outgoing_cross':
      return {
        stroke: 'var(--accent-junyo)',
        stripe: 'var(--accent-junyo)',
        badgeBg: 'var(--accent-junyo-bg)',
        badgeText: 'var(--accent-junyo)',
        label: '他法令・参照先',
      };
    case 'case':
      return {
        stroke: 'var(--accent-case)',
        stripe: 'var(--accent-case)',
        badgeBg: 'var(--accent-case-bg)',
        badgeText: 'var(--accent-case)',
        label: '関連判例',
      };
  }
}

export function CallGraphView({ lawPath, file, onOpenArticle }: CallGraphViewProps) {
  const [graph, setGraph] = useState<ArticleGraphResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [pollTick, setPollTick] = useState(0);

  // Interactive Filters
  const [showSameLaw, setShowSameLaw] = useState(true);
  const [showCrossLaw, setShowCrossLaw] = useState(true);
  const [showCases, setShowCases] = useState(true);
  const [junyoOnly, setJunyoOnly] = useState(false);

  // Selection & Hover
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [hoveredNodeId, setHoveredNodeId] = useState<string | null>(null);
  const [activeHover, setActiveHover] = useState<ActiveHoverState | null>(null);
  const openHoverTimerRef = useRef<number | null>(null);
  const closeHoverTimerRef = useRef<number | null>(null);

  // Pan & Zoom state
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [transform, setTransform] = useState<{ x: number; y: number; scale: number }>({
    x: 24,
    y: 20,
    scale: 1,
  });
  const dragStateRef = useRef<{
    dragging: boolean;
    startX: number;
    startY: number;
    origX: number;
    origY: number;
    moved: boolean;
  }>({ dragging: false, startX: 0, startY: 0, origX: 0, origY: 0, moved: false });
  const [isDragging, setIsDragging] = useState(false);

  // Reset on target article change
  useEffect(() => {
    setPollTick(0);
    setSelectedNodeId(null);
    setHoveredNodeId(null);
    setActiveHover(null);
  }, [lawPath, file]);

  // Fetch /api/article/graph
  useEffect(() => {
    const controller = new AbortController();
    if (pollTick === 0) setLoading(true);
    setError(null);
    let retryTimer: number | null = null;

    api
      .getArticleGraph(
        { law: lawPath, file, max_incoming: 18, max_outgoing: 18, max_cases: 10 },
        controller.signal
      )
      .then((res) => {
        setGraph(res);
        if (res.crossref_index_ready === false) {
          retryTimer = window.setTimeout(() => setPollTick((n) => n + 1), 3000);
        }
      })
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setError(err?.message || '参照関係グラフの取得に失敗しました');
        }
      })
      .finally(() => setLoading(false));

    return () => {
      controller.abort();
      if (retryTimer) window.clearTimeout(retryTimer);
    };
  }, [lawPath, file, pollTick]);

  // Cleanup hover timers
  useEffect(() => {
    return () => {
      if (openHoverTimerRef.current) window.clearTimeout(openHoverTimerRef.current);
      if (closeHoverTimerRef.current) window.clearTimeout(closeHoverTimerRef.current);
    };
  }, []);

  // Count junyo edges for toolbar badge
  const junyoEdgeCount = useMemo(() => {
    if (!graph) return 0;
    return graph.edges.filter((e) => e.edge_type === 'junyo').length;
  }, [graph]);

  // Filter nodes & edges deterministically
  const { visibleNodes, visibleEdges } = useMemo(() => {
    if (!graph) return { visibleNodes: [] as GraphNode[], visibleEdges: [] as GraphEdge[] };

    const centerId = graph.center.id;
    const junyoNeighborIds = new Set<string>([centerId]);
    for (const e of graph.edges) {
      if (e.edge_type === 'junyo') {
        junyoNeighborIds.add(e.source);
        junyoNeighborIds.add(e.target);
      }
    }

    const filteredNodes = graph.nodes.filter((n) => {
      if (n.id === centerId || n.node_type === 'center') return false;
      if (junyoOnly && !junyoNeighborIds.has(n.id)) return false;
      if ((n.node_type === 'incoming_same' || n.node_type === 'outgoing_same') && !showSameLaw) {
        return false;
      }
      if ((n.node_type === 'incoming_cross' || n.node_type === 'outgoing_cross') && !showCrossLaw) {
        return false;
      }
      if (n.node_type === 'case' && !showCases) {
        return false;
      }
      return true;
    });

    const nodeIdSet = new Set<string>([centerId, ...filteredNodes.map((n) => n.id)]);
    const filteredEdges = graph.edges.filter((e) => {
      if (!nodeIdSet.has(e.source) || !nodeIdSet.has(e.target)) return false;
      if (junyoOnly && e.edge_type !== 'junyo') return false;
      return true;
    });

    return { visibleNodes: filteredNodes, visibleEdges: filteredEdges };
  }, [graph, showSameLaw, showCrossLaw, showCases, junyoOnly]);

  // Deterministic 3-Column Layered Layout
  const layout = useMemo(() => {
    if (!graph) {
      return {
        nodeMap: new Map<string, LayoutNode>(),
        nodesList: [] as LayoutNode[],
        dividers: [] as SectionDivider[],
        worldW: 1160,
        worldH: 460,
        leftCount: 0,
        rightOutCount: 0,
        rightCaseCount: 0,
      };
    }

    const incomingSame = visibleNodes.filter((n) => n.node_type === 'incoming_same');
    const incomingCross = visibleNodes.filter((n) => n.node_type === 'incoming_cross');
    const outgoingAll = visibleNodes.filter(
      (n) => n.node_type === 'outgoing_same' || n.node_type === 'outgoing_cross'
    );
    const caseNodes = visibleNodes.filter((n) => n.node_type === 'case');

    const nodeMap = new Map<string, LayoutNode>();
    const nodesList: LayoutNode[] = [];
    const dividers: SectionDivider[] = [];

    // Left column placement
    let leftY = TOP_PAD;
    if (incomingSame.length > 0) {
      dividers.push({
        column: 'left',
        x: LEFT_X,
        y: leftY,
        w: NODE_W,
        label: `同一法令内からの被参照 (${incomingSame.length})`,
        accent: 'var(--accent-ref)',
      });
      leftY += SECTION_HEADER_H;
      for (const n of incomingSame) {
        const ln: LayoutNode = {
          node: n,
          x: LEFT_X,
          y: leftY,
          w: NODE_W,
          h: NODE_H,
          cx: LEFT_X + NODE_W / 2,
          cy: leftY + NODE_H / 2,
          column: 'left',
        };
        nodeMap.set(n.id, ln);
        nodesList.push(ln);
        leftY += NODE_H + NODE_GAP;
      }
      leftY += 12;
    }

    if (incomingCross.length > 0) {
      dividers.push({
        column: 'left',
        x: LEFT_X,
        y: leftY,
        w: NODE_W,
        label: `他法令・政省令からの被参照 (${incomingCross.length})`,
        accent: 'var(--accent-junyo)',
      });
      leftY += SECTION_HEADER_H;
      for (const n of incomingCross) {
        const ln: LayoutNode = {
          node: n,
          x: LEFT_X,
          y: leftY,
          w: NODE_W,
          h: NODE_H,
          cx: LEFT_X + NODE_W / 2,
          cy: leftY + NODE_H / 2,
          column: 'left',
        };
        nodeMap.set(n.id, ln);
        nodesList.push(ln);
        leftY += NODE_H + NODE_GAP;
      }
    }

    // Right column placement
    let rightY = TOP_PAD;
    if (outgoingAll.length > 0) {
      dividers.push({
        column: 'right',
        x: RIGHT_X,
        y: rightY,
        w: NODE_W,
        label: `引用先条文 / OUTGOING (${outgoingAll.length})`,
        accent: 'var(--accent-ref)',
      });
      rightY += SECTION_HEADER_H;
      for (const n of outgoingAll) {
        const ln: LayoutNode = {
          node: n,
          x: RIGHT_X,
          y: rightY,
          w: NODE_W,
          h: NODE_H,
          cx: RIGHT_X + NODE_W / 2,
          cy: rightY + NODE_H / 2,
          column: 'right',
        };
        nodeMap.set(n.id, ln);
        nodesList.push(ln);
        rightY += NODE_H + NODE_GAP;
      }
      rightY += 14;
    }

    if (caseNodes.length > 0) {
      dividers.push({
        column: 'right',
        x: RIGHT_X,
        y: rightY,
        w: NODE_W,
        label: `関連判例 / CASE LAW (${caseNodes.length})`,
        accent: 'var(--accent-case)',
      });
      rightY += SECTION_HEADER_H;
      for (const n of caseNodes) {
        const ln: LayoutNode = {
          node: n,
          x: RIGHT_X,
          y: rightY,
          w: NODE_W,
          h: NODE_H,
          cx: RIGHT_X + NODE_W / 2,
          cy: rightY + NODE_H / 2,
          column: 'right',
        };
        nodeMap.set(n.id, ln);
        nodesList.push(ln);
        rightY += NODE_H + NODE_GAP;
      }
    }

    const contentBottom = Math.max(leftY, rightY, TOP_PAD + CENTER_H + 80);
    const worldH = Math.max(420, contentBottom + BOTTOM_PAD);
    const worldW = RIGHT_X + NODE_W + 48;

    // Vertically center the Focal Node cleanly
    const centerY = Math.max(TOP_PAD + 20, Math.round((worldH - CENTER_H) / 2));
    const centerLn: LayoutNode = {
      node: graph.center,
      x: CENTER_X,
      y: centerY,
      w: CENTER_W,
      h: CENTER_H,
      cx: CENTER_X + CENTER_W / 2,
      cy: centerY + CENTER_H / 2,
      column: 'center',
    };
    nodeMap.set(graph.center.id, centerLn);
    nodesList.push(centerLn);

    return {
      nodeMap,
      nodesList,
      dividers,
      worldW,
      worldH,
      leftCount: incomingSame.length + incomingCross.length,
      rightOutCount: outgoingAll.length,
      rightCaseCount: caseNodes.length,
    };
  }, [graph, visibleNodes]);

  // Fit graph nicely into viewport container
  const fitToViewport = useCallback(() => {
    const el = containerRef.current;
    if (!el) return;
    const vw = el.clientWidth;
    const vh = el.clientHeight;
    if (vw <= 0 || vh <= 0) return;

    const padX = 28;
    const padY = 24;
    const scaleX = (vw - padX * 2) / layout.worldW;
    const scaleY = (vh - padY * 2) / layout.worldH;
    const nextScale = Math.max(0.45, Math.min(1.08, Math.min(scaleX, scaleY)));
    const nextX = Math.round((vw - layout.worldW * nextScale) / 2);
    const nextY = Math.max(16, Math.round((vh - layout.worldH * nextScale) / 2));
    setTransform({ x: nextX, y: nextY, scale: nextScale });
  }, [layout.worldW, layout.worldH]);

  useEffect(() => {
    if (!graph) return;
    const raf = window.requestAnimationFrame(() => fitToViewport());
    return () => window.cancelAnimationFrame(raf);
  }, [graph, fitToViewport]);

  // Zoom controls
  const zoomBy = (factor: number) => {
    const el = containerRef.current;
    if (!el) return;
    const cx = el.clientWidth / 2;
    const cy = el.clientHeight / 2;
    setTransform((prev) => {
      const nextScale = Math.max(0.35, Math.min(2.2, prev.scale * factor));
      const ratio = nextScale / prev.scale;
      return {
        scale: nextScale,
        x: cx - (cx - prev.x) * ratio,
        y: cy - (cy - prev.y) * ratio,
      };
    });
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    e.preventDefault();
    const el = containerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const px = e.clientX - rect.left;
    const py = e.clientY - rect.top;
    const factor = e.deltaY < 0 ? 1.1 : 0.91;
    setTransform((prev) => {
      const nextScale = Math.max(0.35, Math.min(2.2, prev.scale * factor));
      const ratio = nextScale / prev.scale;
      return {
        scale: nextScale,
        x: px - (px - prev.x) * ratio,
        y: py - (py - prev.y) * ratio,
      };
    });
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if ((e.target as HTMLElement).closest('[data-graph-node="true"]')) return;
    if ((e.target as HTMLElement).closest('[data-graph-overlay="true"]')) return;
    dragStateRef.current = {
      dragging: true,
      startX: e.clientX,
      startY: e.clientY,
      origX: transform.x,
      origY: transform.y,
      moved: false,
    };
    setIsDragging(true);
    setActiveHover(null);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragStateRef.current.dragging) return;
    const dx = e.clientX - dragStateRef.current.startX;
    const dy = e.clientY - dragStateRef.current.startY;
    if (Math.abs(dx) > 3 || Math.abs(dy) > 3) {
      dragStateRef.current.moved = true;
    }
    setTransform((prev) => ({
      ...prev,
      x: dragStateRef.current.origX + dx,
      y: dragStateRef.current.origY + dy,
    }));
  };

  const handlePointerUp = () => {
    if (dragStateRef.current.dragging && !dragStateRef.current.moved) {
      setSelectedNodeId(null);
    }
    dragStateRef.current.dragging = false;
    setIsDragging(false);
  };

  const clearHoverPreview = useCallback(() => {
    if (openHoverTimerRef.current) {
      window.clearTimeout(openHoverTimerRef.current);
      openHoverTimerRef.current = null;
    }
    if (closeHoverTimerRef.current) {
      window.clearTimeout(closeHoverTimerRef.current);
      closeHoverTimerRef.current = null;
    }
    setActiveHover(null);
  }, []);

  // Hover popover trigger for statute nodes
  const handleNodeMouseEnter = (node: GraphNode, targetEl: SVGGElement) => {
    setHoveredNodeId(node.id);
    if (dragStateRef.current.dragging) return;
    if (node.id === selectedNodeId) return;
    if (node.node_type === 'center' || node.node_type === 'case') return;
    if (!node.law_path || !node.file) return;

    if (closeHoverTimerRef.current) {
      window.clearTimeout(closeHoverTimerRef.current);
      closeHoverTimerRef.current = null;
    }
    if (openHoverTimerRef.current) {
      window.clearTimeout(openHoverTimerRef.current);
    }

    const rect = targetEl.getBoundingClientRect();
    const span: RefSpan = {
      type: 'reference',
      start: 0,
      end: Array.from(node.title).length,
      text: node.title,
      target_law: node.law_path,
      target_law_title: node.title,
      target_file: node.file,
      target_para: null,
      target_item: null,
      resolved: true,
      ref_kind: node.node_type.includes('cross') ? 'cross_law' : 'same_law',
    };

    openHoverTimerRef.current = window.setTimeout(() => {
      setActiveHover({ span, rect, asOfDate: null });
    }, 260);
  };

  const handleNodeMouseLeave = () => {
    setHoveredNodeId(null);
    if (openHoverTimerRef.current) {
      window.clearTimeout(openHoverTimerRef.current);
      openHoverTimerRef.current = null;
    }
    closeHoverTimerRef.current = window.setTimeout(() => {
      setActiveHover(null);
    }, 180);
  };

  const handleRecenterOnNode = (node: GraphNode) => {
    if (!node.law_path || !node.file) return;
    setActiveHover(null);
    onOpenArticle(
      {
        kind: 'article',
        lawPath: node.law_path,
        file: node.file,
        mode: 'graph',
      },
      'current'
    );
  };

  const handleOpenNode = (node: GraphNode, toSide: boolean) => {
    setActiveHover(null);
    if (node.node_type === 'case' && node.case_id) {
      onOpenArticle(
        {
          kind: 'case',
          caseId: node.case_id,
          court: node.badge || undefined,
          courtGroup: node.court_group || undefined,
          caseTitle: node.title,
          decisionDate: node.decision_date ?? null,
        },
        toSide ? 'side' : 'current'
      );
      return;
    }
    if (node.law_path && node.file) {
      onOpenArticle(
        {
          kind: 'article',
          lawPath: node.law_path,
          file: node.file,
          mode: 'code',
        },
        toSide ? 'side' : 'current'
      );
    }
  };

  // Compute active focus highlight set
  const focusNodeId = hoveredNodeId || selectedNodeId;
  const centerId = graph?.center.id || '';
  const hasFocus = Boolean(focusNodeId && focusNodeId !== centerId);

  const selectedNode = useMemo(() => {
    if (!selectedNodeId || !graph) return null;
    if (selectedNodeId === graph.center.id) return graph.center;
    return graph.nodes.find((n) => n.id === selectedNodeId) || null;
  }, [selectedNodeId, graph]);

  const selectedEdge = useMemo(() => {
    if (!selectedNodeId || !graph) return null;
    return (
      visibleEdges.find((e) => e.source === selectedNodeId || e.target === selectedNodeId) || null
    );
  }, [selectedNodeId, graph, visibleEdges]);

  // Precompute smoothly distributed attachment points on Center node left & right rails
  const renderedEdges = useMemo(() => {
    if (!graph) return [];
    const centerLn = layout.nodeMap.get(graph.center.id);
    if (!centerLn) return [];

    const leftEdges: Array<{ edge: GraphEdge; peer: LayoutNode }> = [];
    const rightEdges: Array<{ edge: GraphEdge; peer: LayoutNode }> = [];

    for (const edge of visibleEdges) {
      const src = layout.nodeMap.get(edge.source);
      const dst = layout.nodeMap.get(edge.target);
      if (!src || !dst) continue;
      const peer = src.column === 'center' ? dst : src;
      if (peer.column === 'left') leftEdges.push({ edge, peer });
      else if (peer.column === 'right') rightEdges.push({ edge, peer });
    }

    leftEdges.sort((a, b) => a.peer.cy - b.peer.cy);
    rightEdges.sort((a, b) => a.peer.cy - b.peer.cy);

    const anchorSpread = (idx: number, total: number) => {
      if (total <= 1) return centerLn.cy;
      const topAnchor = centerLn.y + 22;
      const botAnchor = centerLn.y + centerLn.h - 22;
      return topAnchor + ((botAnchor - topAnchor) * idx) / (total - 1);
    };

    const items: Array<{
      edge: GraphEdge;
      peer: LayoutNode;
      d: string;
      midX: number;
      midY: number;
      color: string;
      dashed: boolean;
      markerId: string;
    }> = [];

    leftEdges.forEach(({ edge, peer }, idx) => {
      const x1 = peer.x + peer.w;
      const y1 = peer.cy;
      const x2 = centerLn.x;
      const y2 = anchorSpread(idx, leftEdges.length);
      const dx = x2 - x1;
      const d = `M ${x1} ${y1} C ${x1 + dx * 0.48} ${y1}, ${x2 - dx * 0.48} ${y2}, ${x2} ${y2}`;
      const isJunyo = edge.edge_type === 'junyo';
      const isCross = peer.node.node_type === 'incoming_cross';
      items.push({
        edge,
        peer,
        d,
        midX: (x1 + x2) / 2,
        midY: (y1 + y2) / 2,
        color: isJunyo
          ? 'var(--accent-mishiko)'
          : isCross
            ? 'var(--accent-junyo)'
            : 'var(--accent-ref)',
        dashed: isJunyo,
        markerId: isJunyo ? 'arrow-junyo' : isCross ? 'arrow-cross' : 'arrow-ref',
      });
    });

    rightEdges.forEach(({ edge, peer }, idx) => {
      const xCenter = centerLn.x + centerLn.w;
      const yCenter = anchorSpread(idx, rightEdges.length);
      const xPeer = peer.x;
      const yPeer = peer.cy;
      const isCase = edge.edge_type === 'case_cites' || peer.node.node_type === 'case';
      const isJunyo = edge.edge_type === 'junyo';
      const isCross = peer.node.node_type === 'outgoing_cross';

      // Case edges point semantically from Case -> Center; Outgoing edges point Center -> Target
      const dx = xPeer - xCenter;
      const d = isCase
        ? `M ${xPeer} ${yPeer} C ${xPeer - dx * 0.48} ${yPeer}, ${xCenter + dx * 0.48} ${yCenter}, ${xCenter} ${yCenter}`
        : `M ${xCenter} ${yCenter} C ${xCenter + dx * 0.48} ${yCenter}, ${xPeer - dx * 0.48} ${yPeer}, ${xPeer} ${yPeer}`;

      items.push({
        edge,
        peer,
        d,
        midX: (xCenter + xPeer) / 2,
        midY: (yCenter + yPeer) / 2,
        color: isCase
          ? 'var(--accent-case)'
          : isJunyo
            ? 'var(--accent-mishiko)'
            : isCross
              ? 'var(--accent-junyo)'
              : 'var(--accent-ref)',
        dashed: isJunyo,
        markerId: isCase
          ? 'arrow-case'
          : isJunyo
            ? 'arrow-junyo'
            : isCross
              ? 'arrow-cross'
              : 'arrow-ref',
      });
    });

    return items;
  }, [graph, layout.nodeMap, visibleEdges]);

  if (loading) {
    return (
      <div
        className="flex-1 flex items-center justify-center gap-2 text-xs"
        style={{ color: 'var(--text-muted)' }}
      >
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>参照関係グラフ（他法令・政省令・判例）を構築中…</span>
      </div>
    );
  }

  if (error || !graph) {
    return (
      <div className="flex-1 flex flex-col items-center justify-center p-8 text-center space-y-2">
        <div className="text-sm font-semibold" style={{ color: 'var(--diff-del-text)' }}>
          参照グラフを読み込めませんでした
        </div>
        <p className="text-xs max-w-md" style={{ color: 'var(--text-muted)' }}>
          {error || 'グラフデータを取得できませんでした。'}
        </p>
      </div>
    );
  }

  const sameCount =
    graph.stats.incoming_same_count +
    graph.nodes.filter((n) => n.node_type === 'outgoing_same').length;
  const crossCount =
    graph.stats.incoming_cross_count +
    graph.nodes.filter((n) => n.node_type === 'outgoing_cross').length;

  return (
    <div className="flex flex-col h-full min-h-0 select-none">
      {/* Interactive Controls Toolbar */}
      <div
        className="px-3 py-1.5 border-b flex items-center justify-between gap-2 flex-wrap shrink-0"
        style={{
          backgroundColor: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {/* Left: Filter Toggles */}
        <div className="flex items-center gap-1.5 flex-wrap">
          <button
            type="button"
            onClick={() => setShowSameLaw((v) => !v)}
            className="h-6 px-2 rounded border text-[11px] inline-flex items-center gap-1.5 transition-colors cursor-pointer"
            style={{
              backgroundColor: showSameLaw ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
              borderColor: showSameLaw
                ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                : 'var(--border-default)',
              color: showSameLaw ? 'var(--accent-ref)' : 'var(--text-muted)',
            }}
          >
            <span
              className="w-2 h-2 rounded-full"
              style={{ backgroundColor: 'var(--accent-ref)', opacity: showSameLaw ? 1 : 0.35 }}
            />
            <span>同一法</span>
            <span className="font-mono-ide text-[10px] opacity-80">{sameCount}</span>
          </button>

          <button
            type="button"
            onClick={() => setShowCrossLaw((v) => !v)}
            className="h-6 px-2 rounded border text-[11px] inline-flex items-center gap-1.5 transition-colors cursor-pointer"
            style={{
              backgroundColor: showCrossLaw ? 'var(--accent-junyo-bg)' : 'var(--bg-canvas)',
              borderColor: showCrossLaw ? 'var(--accent-junyo-border)' : 'var(--border-default)',
              color: showCrossLaw ? 'var(--accent-junyo)' : 'var(--text-muted)',
            }}
          >
            <span
              className="w-2 h-2 rounded-full"
              style={{ backgroundColor: 'var(--accent-junyo)', opacity: showCrossLaw ? 1 : 0.35 }}
            />
            <span>他法・政省令</span>
            <span className="font-mono-ide text-[10px] opacity-80">{crossCount}</span>
          </button>

          <button
            type="button"
            onClick={() => setShowCases((v) => !v)}
            className="h-6 px-2 rounded border text-[11px] inline-flex items-center gap-1.5 transition-colors cursor-pointer"
            style={{
              backgroundColor: showCases ? 'var(--accent-case-bg)' : 'var(--bg-canvas)',
              borderColor: showCases ? 'var(--accent-case-border)' : 'var(--border-default)',
              color: showCases ? 'var(--accent-case)' : 'var(--text-muted)',
            }}
          >
            <span
              className="w-2 h-2 rounded-full"
              style={{ backgroundColor: 'var(--accent-case)', opacity: showCases ? 1 : 0.35 }}
            />
            <span>判例</span>
            <span className="font-mono-ide text-[10px] opacity-80">{graph.stats.case_count}</span>
          </button>

          <button
            type="button"
            onClick={() => setJunyoOnly((v) => !v)}
            className="h-6 px-2 rounded border text-[11px] inline-flex items-center gap-1 transition-colors cursor-pointer"
            style={{
              backgroundColor: junyoOnly ? 'var(--accent-mishiko-bg)' : 'var(--bg-canvas)',
              borderColor: junyoOnly ? 'var(--accent-mishiko-border)' : 'var(--border-default)',
              color: junyoOnly ? 'var(--accent-mishiko)' : 'var(--text-muted)',
            }}
            title="準用（破線エッジ）のみを表示"
          >
            <Zap className="w-3 h-3" />
            <span>準用のみ</span>
            {junyoEdgeCount > 0 && (
              <span className="font-mono-ide text-[10px] opacity-85">{junyoEdgeCount}</span>
            )}
          </button>

          {!graph.crossref_index_ready && (
            <span
              className="inline-flex items-center gap-1 text-[10.5px] px-1.5"
              style={{ color: 'var(--text-muted)' }}
            >
              <Loader2 className="w-3 h-3 animate-spin" style={{ color: 'var(--accent-junyo)' }} />
              <span>他法令インデックス構築中…</span>
            </span>
          )}
        </div>

        {/* Right: Zoom Controls */}
        <div className="flex items-center gap-1 text-[11px]">
          <button
            type="button"
            onClick={() => zoomBy(0.85)}
            title="縮小"
            className="h-6 w-6 rounded border inline-flex items-center justify-center cursor-pointer hover:bg-white/5"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
          >
            <ZoomOut className="w-3.5 h-3.5" />
          </button>
          <span
            className="font-mono-ide text-[10.5px] w-10 text-center"
            style={{ color: 'var(--text-muted)' }}
          >
            {Math.round(transform.scale * 100)}%
          </span>
          <button
            type="button"
            onClick={() => zoomBy(1.18)}
            title="拡大"
            className="h-6 w-6 rounded border inline-flex items-center justify-center cursor-pointer hover:bg-white/5"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
          >
            <ZoomIn className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={fitToViewport}
            title="グラフ全体を画面にフィット"
            className="h-6 px-2 rounded border inline-flex items-center gap-1 cursor-pointer hover:bg-white/5"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
          >
            <Maximize2 className="w-3 h-3" />
            <span>フィット</span>
          </button>
        </div>
      </div>

      {/* Main Architectural Interactive SVG Canvas */}
      <div
        ref={containerRef}
        onWheel={handleWheel}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerLeave={handlePointerUp}
        className={`relative flex-1 min-h-0 overflow-hidden ${
          isDragging ? 'cursor-grabbing' : 'cursor-grab'
        }`}
        style={{ backgroundColor: 'var(--bg-canvas)' }}
      >
        <svg className="w-full h-full block" role="img" aria-label="条文の参照関係グラフ">
          <defs>
            {/* Subtle Architectural Dot Grid */}
            <pattern
              id="callgraph-dot-grid"
              width="24"
              height="24"
              patternUnits="userSpaceOnUse"
            >
              <circle cx="1.5" cy="1.5" r="1" fill="var(--border-subtle)" />
            </pattern>

            {/* Arrowhead Markers */}
            <marker
              id="arrow-ref"
              viewBox="0 0 10 10"
              refX="8.5"
              refY="5"
              markerWidth="6"
              markerHeight="6"
              orient="auto"
            >
              <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="var(--accent-ref)" />
            </marker>
            <marker
              id="arrow-cross"
              viewBox="0 0 10 10"
              refX="8.5"
              refY="5"
              markerWidth="6"
              markerHeight="6"
              orient="auto"
            >
              <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="var(--accent-junyo)" />
            </marker>
            <marker
              id="arrow-junyo"
              viewBox="0 0 10 10"
              refX="8.5"
              refY="5"
              markerWidth="6"
              markerHeight="6"
              orient="auto"
            >
              <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="var(--accent-mishiko)" />
            </marker>
            <marker
              id="arrow-case"
              viewBox="0 0 10 10"
              refX="8.5"
              refY="5"
              markerWidth="6"
              markerHeight="6"
              orient="auto"
            >
              <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="var(--accent-case)" />
            </marker>
          </defs>

          {/* Dot-grid background */}
          <rect width="100%" height="100%" fill="url(#callgraph-dot-grid)" />

          {/* Pan/Zoom World Layer */}
          <g transform={`translate(${transform.x}, ${transform.y}) scale(${transform.scale})`}>
            {/* 3-Column Architectural Top Headers */}
            <g>
              <text
                x={LEFT_X}
                y={28}
                fill="var(--text-muted)"
                fontSize="11"
                fontWeight="700"
                letterSpacing="0.06em"
              >
                引用元 / INCOMING ({layout.leftCount})
              </text>
              <line
                x1={LEFT_X}
                y1={36}
                x2={LEFT_X + NODE_W}
                y2={36}
                stroke="var(--border-default)"
                strokeWidth="1"
              />

              <text
                x={CENTER_X + CENTER_W / 2}
                y={28}
                textAnchor="middle"
                fill="var(--accent-primary)"
                fontSize="11"
                fontWeight="700"
                letterSpacing="0.06em"
              >
                対象条文 / FOCAL ARTICLE
              </text>
              <line
                x1={CENTER_X}
                y1={36}
                x2={CENTER_X + CENTER_W}
                y2={36}
                stroke="var(--accent-primary)"
                strokeOpacity="0.45"
                strokeWidth="1"
              />

              <text
                x={RIGHT_X}
                y={28}
                fill="var(--text-muted)"
                fontSize="11"
                fontWeight="700"
                letterSpacing="0.06em"
              >
                引用先・関連判例 / OUTGOING ({layout.rightOutCount + layout.rightCaseCount})
              </text>
              <line
                x1={RIGHT_X}
                y1={36}
                x2={RIGHT_X + NODE_W}
                y2={36}
                stroke="var(--border-default)"
                strokeWidth="1"
              />
            </g>

            {/* Section Sub-Headers */}
            {layout.dividers.map((div, i) => (
              <g key={`${div.column}-${i}`}>
                <circle cx={div.x + 5} cy={div.y + 11} r="3" fill={div.accent} />
                <text
                  x={div.x + 14}
                  y={div.y + 15}
                  fill="var(--text-secondary)"
                  fontSize="10.5"
                  fontWeight="600"
                >
                  {div.label}
                </text>
              </g>
            ))}

            {/* Empty-column helpful hints */}
            {layout.leftCount === 0 && (
              <g>
                <rect
                  x={LEFT_X}
                  y={TOP_PAD + 20}
                  width={NODE_W}
                  height={64}
                  rx="8"
                  fill="var(--bg-surface)"
                  stroke="var(--border-subtle)"
                  strokeDasharray="4 4"
                />
                <text
                  x={LEFT_X + NODE_W / 2}
                  y={TOP_PAD + 56}
                  textAnchor="middle"
                  fill="var(--text-muted)"
                  fontSize="11"
                >
                  表示条件に該当する引用元なし
                </text>
              </g>
            )}

            {layout.rightOutCount + layout.rightCaseCount === 0 && (
              <g>
                <rect
                  x={RIGHT_X}
                  y={TOP_PAD + 20}
                  width={NODE_W}
                  height={64}
                  rx="8"
                  fill="var(--bg-surface)"
                  stroke="var(--border-subtle)"
                  strokeDasharray="4 4"
                />
                <text
                  x={RIGHT_X + NODE_W / 2}
                  y={TOP_PAD + 56}
                  textAnchor="middle"
                  fill="var(--text-muted)"
                  fontSize="11"
                >
                  表示条件に該当する引用先・判例なし
                </text>
              </g>
            )}

            {/* Cubic Bezier Edges */}
            <g>
              {renderedEdges.map((item) => {
                const isIncident =
                  !hasFocus ||
                  item.edge.source === focusNodeId ||
                  item.edge.target === focusNodeId;
                const opacity = hasFocus ? (isIncident ? 0.96 : 0.14) : 0.58;
                const strokeWidth = hasFocus && isIncident ? 2.2 : 1.45;

                return (
                  <g key={item.edge.id} style={{ transition: 'opacity 140ms ease' }} opacity={opacity}>
                    <path
                      d={item.d}
                      fill="none"
                      stroke={item.color}
                      strokeWidth={strokeWidth}
                      strokeDasharray={item.dashed ? '5 4' : undefined}
                      markerEnd={`url(#${item.markerId})`}
                    />
                    {item.edge.edge_type === 'junyo' && (
                      <g transform={`translate(${item.midX}, ${item.midY})`}>
                        <rect
                          x="-18"
                          y="-9"
                          width="36"
                          height="18"
                          rx="9"
                          fill="var(--bg-elevated)"
                          stroke="var(--accent-mishiko)"
                          strokeWidth="1"
                        />
                        <text
                          x="0"
                          y="3.5"
                          textAnchor="middle"
                          fill="var(--accent-mishiko)"
                          fontSize="9.5"
                          fontWeight="700"
                        >
                          準用
                        </text>
                      </g>
                    )}
                  </g>
                );
              })}
            </g>

            {/* Nodes */}
            <g>
              {layout.nodesList.map((ln) => {
                const { node } = ln;
                const accent = getNodeAccent(node.node_type);
                const isCenter = node.node_type === 'center';
                const isSelected = selectedNodeId === node.id;
                const isHovered = hoveredNodeId === node.id;
                const isDimmed = hasFocus && !isCenter && focusNodeId !== node.id;

                if (isCenter) {
                  return (
                    <g
                      key={node.id}
                      data-graph-node="true"
                      onClick={(e) => {
                        e.stopPropagation();
                        clearHoverPreview();
                        setSelectedNodeId(node.id);
                      }}
                      className="cursor-pointer"
                    >
                      {/* Outer architectural telemetry frame */}
                      <rect
                        x={ln.x - 6}
                        y={ln.y - 6}
                        width={ln.w + 12}
                        height={ln.h + 12}
                        rx="14"
                        fill="var(--accent-ref-bg)"
                        stroke="var(--accent-primary)"
                        strokeOpacity="0.35"
                        strokeDasharray="4 4"
                      />
                      {/* Main focal elevated card */}
                      <rect
                        x={ln.x}
                        y={ln.y}
                        width={ln.w}
                        height={ln.h}
                        rx="10"
                        fill="var(--bg-elevated)"
                        stroke="var(--accent-primary)"
                        strokeWidth={isSelected ? '2.4' : '1.8'}
                      />
                      {/* Top accent strip */}
                      <rect
                        x={ln.x}
                        y={ln.y}
                        width={ln.w}
                        height="26"
                        rx="10"
                        fill="var(--accent-ref-bg)"
                      />
                      <text
                        x={ln.x + 12}
                        y={ln.y + 17}
                        fill="var(--accent-primary)"
                        fontSize="10.5"
                        fontWeight="700"
                      >
                        {node.badge || '現在の条文'}
                      </text>
                      {node.has_mishiko && (
                        <text
                          x={ln.x + ln.w - 12}
                          y={ln.y + 17}
                          textAnchor="end"
                          fill="var(--accent-mishiko)"
                          fontSize="10"
                          fontWeight="600"
                        >
                          ✦ 施行予定あり
                        </text>
                      )}

                      {/* Focal Title & Subtitle */}
                      <text
                        x={ln.x + 14}
                        y={ln.y + 52}
                        fill="var(--text-primary)"
                        fontSize="14"
                        fontWeight="700"
                      >
                        {truncateLabel(node.title, 18)}
                      </text>
                      {node.subtitle && (
                        <text
                          x={ln.x + 14}
                          y={ln.y + 73}
                          fill="var(--text-secondary)"
                          fontSize="11.5"
                        >
                          {truncateLabel(node.subtitle, 22)}
                        </text>
                      )}

                      {/* Bottom Telemetry Summary Strip */}
                      <line
                        x1={ln.x + 12}
                        y1={ln.y + 92}
                        x2={ln.x + ln.w - 12}
                        y2={ln.y + 92}
                        stroke="var(--border-subtle)"
                        strokeWidth="1"
                      />
                      <text
                        x={ln.x + 14}
                        y={ln.y + 112}
                        fill="var(--text-secondary)"
                        fontSize="10.5"
                        fontFamily="JetBrains Mono, monospace"
                      >
                        ← 被参照 {graph.stats.incoming_same_count + graph.stats.incoming_cross_count}
                      </text>
                      <text
                        x={ln.x + ln.w / 2 + 4}
                        y={ln.y + 112}
                        textAnchor="middle"
                        fill="var(--accent-ref)"
                        fontSize="10.5"
                        fontFamily="JetBrains Mono, monospace"
                      >
                        → 参照 {graph.stats.outgoing_count}
                      </text>
                      <text
                        x={ln.x + ln.w - 14}
                        y={ln.y + 112}
                        textAnchor="end"
                        fill="var(--accent-case)"
                        fontSize="10.5"
                        fontFamily="JetBrains Mono, monospace"
                      >
                        判例 {graph.stats.case_count}
                      </text>
                    </g>
                  );
                }

                const badgeText = node.badge || (node.node_type === 'case' ? '判例' : '条文');
                const subLine =
                  node.node_type === 'case'
                    ? [node.decision_date, node.subtitle].filter(Boolean).join(' · ')
                    : node.subtitle || '';

                return (
                  <g
                    key={node.id}
                    data-graph-node="true"
                    opacity={isDimmed ? 0.35 : 1}
                    style={{ transition: 'opacity 140ms ease' }}
                    className="cursor-pointer"
                    onMouseEnter={(e) => handleNodeMouseEnter(node, e.currentTarget)}
                    onMouseLeave={handleNodeMouseLeave}
                    onClick={(e) => {
                      e.stopPropagation();
                      clearHoverPreview();
                      setSelectedNodeId(node.id);
                    }}
                    onDoubleClick={(e) => {
                      e.stopPropagation();
                      clearHoverPreview();
                      if (node.node_type === 'case') handleOpenNode(node, false);
                      else handleRecenterOnNode(node);
                    }}
                  >
                    {/* Card Base */}
                    <rect
                      x={ln.x}
                      y={ln.y}
                      width={ln.w}
                      height={ln.h}
                      rx="8"
                      fill="var(--bg-elevated)"
                      stroke={isSelected || isHovered ? accent.stroke : 'var(--border-default)'}
                      strokeWidth={isSelected ? '2' : isHovered ? '1.6' : '1'}
                    />
                    {/* Left Color Accent Rail */}
                    <rect
                      x={ln.x}
                      y={ln.y + 6}
                      width="3.5"
                      height={ln.h - 12}
                      rx="2"
                      fill={accent.stripe}
                    />

                    {/* Top Row: Badge + Ref Count / Mishiko Dot */}
                    <rect
                      x={ln.x + 11}
                      y={ln.y + 7}
                      width={Math.min(82, Math.max(36, Array.from(badgeText).length * 10 + 12))}
                      height="15"
                      rx="4"
                      fill={accent.badgeBg}
                    />
                    <text
                      x={ln.x + 16}
                      y={ln.y + 18}
                      fill={accent.badgeText}
                      fontSize="9.5"
                      fontWeight="600"
                    >
                      {truncateLabel(badgeText, 8)}
                    </text>

                    {node.ref_count > 1 && (
                      <text
                        x={ln.x + ln.w - 10}
                        y={ln.y + 18}
                        textAnchor="end"
                        fill="var(--text-muted)"
                        fontSize="10"
                        fontFamily="JetBrains Mono, monospace"
                      >
                        ×{node.ref_count}
                      </text>
                    )}

                    {node.has_mishiko && (
                      <circle
                        cx={ln.x + ln.w - (node.ref_count > 1 ? 34 : 14)}
                        cy={ln.y + 14.5}
                        r="3"
                        fill="var(--accent-mishiko)"
                      />
                    )}

                    {/* Title */}
                    <text
                      x={ln.x + 11}
                      y={ln.y + 37}
                      fill="var(--text-primary)"
                      fontSize="11.5"
                      fontWeight="600"
                    >
                      {truncateLabel(node.title, 19)}
                    </text>

                    {/* Subtitle */}
                    {subLine && (
                      <text
                        x={ln.x + 11}
                        y={ln.y + 51}
                        fill="var(--text-muted)"
                        fontSize="9.8"
                      >
                        {truncateLabel(subLine, 24)}
                      </text>
                    )}
                  </g>
                );
              })}
            </g>
          </g>
        </svg>

        {/* Bottom-Left Compact Legend & Interaction Hint */}
        <div
          data-graph-overlay="true"
          className="absolute left-3 bottom-3 px-2.5 py-1.5 rounded-md border flex items-center gap-3 flex-wrap text-[10px] backdrop-blur-sm z-10"
          style={{
            backgroundColor: 'color-mix(in srgb, var(--bg-elevated) 90%, transparent)',
            borderColor: 'var(--border-default)',
            color: 'var(--text-muted)',
            maxWidth:
              selectedNode && selectedNode.node_type !== 'center'
                ? 'calc(100% - 352px)'
                : 'calc(100% - 24px)',
          }}
        >
          <span className="inline-flex items-center gap-1 shrink-0">
            <span className="w-4 h-[2px] inline-block" style={{ backgroundColor: 'var(--accent-ref)' }} />
            <span>同一法</span>
          </span>
          <span className="inline-flex items-center gap-1 shrink-0">
            <span className="w-4 h-[2px] inline-block" style={{ backgroundColor: 'var(--accent-junyo)' }} />
            <span>他法・政省令</span>
          </span>
          <span className="inline-flex items-center gap-1 shrink-0">
            <span
              className="w-4 h-0 inline-block border-t-2 border-dashed"
              style={{ borderColor: 'var(--accent-mishiko)' }}
            />
            <span>準用</span>
          </span>
          <span className="inline-flex items-center gap-1 shrink-0">
            <span className="w-4 h-[2px] inline-block" style={{ backgroundColor: 'var(--accent-case)' }} />
            <span>判例引用</span>
          </span>
          {!(selectedNode && selectedNode.node_type !== 'center') && (
            <span className="hidden md:inline opacity-75">
              ドラッグで移動・ホイールでズーム・ダブルクリックでグラフ再描画
            </span>
          )}
        </div>

        {/* Bottom-Right Selected Node Quick Action Card */}
        {selectedNode && selectedNode.node_type !== 'center' && (
          <div
            data-graph-overlay="true"
            className="absolute right-3 bottom-3 w-80 rounded-lg border p-3 space-y-2.5 z-20"
            style={{
              backgroundColor: 'var(--bg-elevated)',
              borderColor: 'var(--border-default)',
              boxShadow: 'var(--shadow-popover)',
            }}
          >
            <div className="flex items-start justify-between gap-2">
              <div className="space-y-1 min-w-0">
                <div className="flex items-center gap-1.5 flex-wrap">
                  <span
                    className="px-1.5 py-0.5 rounded text-[10px] font-semibold"
                    style={{
                      backgroundColor: getNodeAccent(selectedNode.node_type).badgeBg,
                      color: getNodeAccent(selectedNode.node_type).badgeText,
                    }}
                  >
                    {selectedNode.badge || getNodeAccent(selectedNode.node_type).label}
                  </span>
                  {selectedEdge?.edge_type === 'junyo' && (
                    <span
                      className="px-1.5 py-0.5 rounded text-[10px] font-semibold inline-flex items-center gap-0.5"
                      style={{
                        backgroundColor: 'var(--accent-mishiko-bg)',
                        color: 'var(--accent-mishiko)',
                      }}
                    >
                      <Zap className="w-2.5 h-2.5" />
                      準用
                    </span>
                  )}
                  {selectedNode.has_mishiko && (
                    <span
                      className="px-1.5 py-0.5 rounded text-[10px] inline-flex items-center gap-0.5"
                      style={{
                        backgroundColor: 'var(--accent-mishiko-bg)',
                        color: 'var(--accent-mishiko)',
                      }}
                    >
                      <Sparkles className="w-2.5 h-2.5" />
                      未施行
                    </span>
                  )}
                  {selectedNode.ref_count > 1 && (
                    <span
                      className="font-mono-ide text-[10px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      参照 ×{selectedNode.ref_count}
                    </span>
                  )}
                </div>

                <div
                  className="text-xs font-bold leading-snug"
                  style={{ color: 'var(--text-primary)' }}
                >
                  {selectedNode.title}
                </div>

                {(selectedNode.decision_date || selectedNode.subtitle) && (
                  <div className="text-[11px] leading-snug" style={{ color: 'var(--text-secondary)' }}>
                    {[selectedNode.decision_date, selectedNode.subtitle].filter(Boolean).join(' — ')}
                  </div>
                )}
              </div>

              <button
                type="button"
                onClick={() => setSelectedNodeId(null)}
                className="p-1 rounded hover:bg-white/10 shrink-0 cursor-pointer"
                style={{ color: 'var(--text-muted)' }}
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>

            <div className="flex items-center gap-1.5 flex-wrap pt-1 border-t" style={{ borderColor: 'var(--border-subtle)' }}>
              {selectedNode.node_type === 'case' ? (
                <>
                  <button
                    type="button"
                    onClick={() => handleOpenNode(selectedNode, false)}
                    className="px-2.5 py-1 rounded text-[11px] font-semibold inline-flex items-center gap-1 cursor-pointer"
                    style={{
                      backgroundColor: 'var(--accent-case-bg)',
                      color: 'var(--accent-case)',
                    }}
                  >
                    <Landmark className="w-3 h-3" />
                    <span>判例を開く</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => handleOpenNode(selectedNode, true)}
                    className="px-2.5 py-1 rounded text-[11px] inline-flex items-center gap-1 cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-hover)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    <Columns2 className="w-3 h-3" />
                    <span>分割で開く</span>
                  </button>
                </>
              ) : (
                <>
                  <button
                    type="button"
                    onClick={() => handleRecenterOnNode(selectedNode)}
                    className="px-2.5 py-1 rounded text-[11px] font-semibold inline-flex items-center gap-1 cursor-pointer"
                    style={{
                      backgroundColor: 'var(--accent-junyo-bg)',
                      color: 'var(--accent-junyo)',
                    }}
                  >
                    <Network className="w-3 h-3" />
                    <span>この条文を中心に再描画</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => handleOpenNode(selectedNode, false)}
                    className="px-2 py-1 rounded text-[11px] font-medium inline-flex items-center gap-1 cursor-pointer"
                    style={{
                      backgroundColor: 'var(--accent-ref-bg)',
                      color: 'var(--accent-ref)',
                    }}
                  >
                    <FileCode2 className="w-3 h-3" />
                    <span>本文を開く</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => handleOpenNode(selectedNode, true)}
                    className="px-2 py-1 rounded text-[11px] inline-flex items-center gap-1 cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-hover)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    <Columns2 className="w-3 h-3" />
                    <span>分割で開く</span>
                  </button>
                </>
              )}
            </div>
          </div>
        )}

        {/* Statute Hover Popover Preview */}
        <HoverPopover
          hover={activeHover}
          onMouseEnterPopover={() => {
            if (closeHoverTimerRef.current) {
              window.clearTimeout(closeHoverTimerRef.current);
              closeHoverTimerRef.current = null;
            }
          }}
          onMouseLeavePopover={() => {
            closeHoverTimerRef.current = window.setTimeout(() => setActiveHover(null), 150);
          }}
          onJumpRef={(span, toSide) => {
            setActiveHover(null);
            if (!span.resolved || !span.target_law || !span.target_file) return;
            onOpenArticle(
              {
                kind: 'article',
                lawPath: span.target_law,
                lawTitle: span.target_law_title || undefined,
                file: span.target_file,
                mode: 'code',
              },
              toSide ? 'side' : 'current'
            );
          }}
          onJumpDef={() => {}}
        />
      </div>
    </div>
  );
}
