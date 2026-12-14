import { useCallback, useEffect, useMemo, useState } from 'react';
import { api } from '../api/client';
import type {
  AnnotationCreateRequest,
  AnnotationItem,
  AnnotationUpdateRequest,
  ProjectCreateRequest,
  ProjectSummary,
  ProjectUpdateRequest,
  WorkspaceExportResponse,
} from '../types/api';

const ACTIVE_PROJECT_STORAGE_KEY = 'lawide_active_project_v1';

function loadStoredProjectId(): string {
  try {
    return localStorage.getItem(ACTIVE_PROJECT_STORAGE_KEY) || 'default';
  } catch {
    return 'default';
  }
}

function sortProjects(list: ProjectSummary[]): ProjectSummary[] {
  return [...list].sort((a, b) => {
    const aPinned = a.pinned ? 1 : 0;
    const bPinned = b.pinned ? 1 : 0;
    if (aPinned !== bPinned) return bPinned - aPinned;
    const aArch = a.archived ? 1 : 0;
    const bArch = b.archived ? 1 : 0;
    if (aArch !== bArch) return aArch - bArch;
    if (a.id === 'default' && b.id !== 'default') return -1;
    if (b.id === 'default' && a.id !== 'default') return 1;
    return (b.updated_at || '').localeCompare(a.updated_at || '');
  });
}

export interface WorkspaceNotesController {
  projects: ProjectSummary[];
  allProjects: ProjectSummary[];
  archivedProjects: ProjectSummary[];
  annotations: AnnotationItem[];
  activeProjectAnnotations: AnnotationItem[];
  activeProjectId: string;
  activeProject: ProjectSummary | null;
  totalNoteCount: number;
  loading: boolean;
  error: string | null;
  setActiveProjectId: (projectId: string) => void;
  refresh: () => Promise<void>;
  createProject: (body: ProjectCreateRequest) => Promise<ProjectSummary>;
  updateProject: (projectId: string, body: ProjectUpdateRequest) => Promise<ProjectSummary>;
  duplicateProject: (projectId: string, newName?: string) => Promise<ProjectSummary>;
  archiveProject: (projectId: string, archived: boolean) => Promise<ProjectSummary>;
  pinProject: (projectId: string, pinned: boolean) => Promise<ProjectSummary>;
  deleteProject: (projectId: string) => Promise<void>;
  createAnnotation: (body: AnnotationCreateRequest) => Promise<AnnotationItem>;
  updateAnnotation: (
    annotationId: string,
    body: AnnotationUpdateRequest
  ) => Promise<AnnotationItem>;
  deleteAnnotation: (annotationId: string) => Promise<void>;
  exportProject: (
    projectId: string,
    format: 'markdown' | 'json'
  ) => Promise<WorkspaceExportResponse>;
  getAnnotationsForTarget: (
    kind: 'article' | 'case',
    lawPath?: string | null,
    file?: string | null,
    caseId?: string | null
  ) => AnnotationItem[];
}

export function useWorkspaceNotes(enabled = true): WorkspaceNotesController {
  const [allProjects, setAllProjects] = useState<ProjectSummary[]>([]);
  const [annotations, setAnnotations] = useState<AnnotationItem[]>([]);
  const [activeProjectId, setActiveProjectIdState] = useState<string>(loadStoredProjectId);
  const [loading, setLoading] = useState<boolean>(enabled);
  const [error, setError] = useState<string | null>(null);

  const setActiveProjectId = useCallback((projectId: string) => {
    setActiveProjectIdState(projectId);
    try {
      localStorage.setItem(ACTIVE_PROJECT_STORAGE_KEY, projectId);
    } catch {
      // ignore storage errors
    }
  }, []);

  const refresh = useCallback(async () => {
    if (!enabled) return;
    setLoading(true);
    setError(null);
    try {
      const [projRes, annRes] = await Promise.all([
        api.getWorkspaceProjects({ include_archived: true }),
        api.getWorkspaceAnnotations(),
      ]);
      const sorted = sortProjects(projRes.projects);
      setAllProjects(sorted);
      setAnnotations(annRes.items);

      // Ensure activeProjectId points to an existing project
      if (sorted.length > 0) {
        setActiveProjectIdState((curr) => {
          if (sorted.some((p) => p.id === curr)) return curr;
          const fallback =
            sorted.find((p) => p.id === 'default')?.id ??
            sorted.find((p) => !p.archived)?.id ??
            sorted[0].id;
          try {
            localStorage.setItem(ACTIVE_PROJECT_STORAGE_KEY, fallback);
          } catch {
            // ignore
          }
          return fallback;
        });
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'ノートの読み込みに失敗しました');
    } finally {
      setLoading(false);
    }
  }, [enabled]);

  useEffect(() => {
    if (!enabled) {
      setLoading(false);
      return;
    }
    let active = true;
    const controller = new AbortController();

    setLoading(true);
    Promise.all([
      api.getWorkspaceProjects({ include_archived: true }, controller.signal),
      api.getWorkspaceAnnotations({}, controller.signal),
    ])
      .then(([projRes, annRes]) => {
        if (!active) return;
        const sorted = sortProjects(projRes.projects);
        setAllProjects(sorted);
        setAnnotations(annRes.items);
        setError(null);
        if (sorted.length > 0) {
          setActiveProjectIdState((curr) => {
            if (sorted.some((p) => p.id === curr)) return curr;
            const fallback =
              sorted.find((p) => p.id === 'default')?.id ??
              sorted.find((p) => !p.archived)?.id ??
              sorted[0].id;
            try {
              localStorage.setItem(ACTIVE_PROJECT_STORAGE_KEY, fallback);
            } catch {
              // ignore
            }
            return fallback;
          });
        }
      })
      .catch((err) => {
        if (!active || err?.name === 'AbortError') return;
        setError(err instanceof Error ? err.message : 'ノートの読み込みに失敗しました');
      })
      .finally(() => {
        if (active) setLoading(false);
      });

    return () => {
      active = false;
      controller.abort();
    };
  }, [enabled]);

  const createProject = useCallback(
    async (body: ProjectCreateRequest): Promise<ProjectSummary> => {
      const created = await api.createWorkspaceProject(body);
      setAllProjects((prev) => sortProjects([...prev, created]));
      setActiveProjectId(created.id);
      return created;
    },
    [setActiveProjectId]
  );

  const updateProject = useCallback(
    async (projectId: string, body: ProjectUpdateRequest): Promise<ProjectSummary> => {
      const updated = await api.updateWorkspaceProject(projectId, body);
      setAllProjects((prev) =>
        sortProjects(prev.map((p) => (p.id === projectId ? updated : p)))
      );
      return updated;
    },
    []
  );

  const duplicateProject = useCallback(
    async (projectId: string, newName?: string): Promise<ProjectSummary> => {
      const duplicated = await api.duplicateWorkspaceProject(
        projectId,
        newName ? { name: newName } : {}
      );
      await refresh();
      setActiveProjectId(duplicated.id);
      return duplicated;
    },
    [refresh, setActiveProjectId]
  );

  const archiveProject = useCallback(
    async (projectId: string, archived: boolean): Promise<ProjectSummary> => {
      const updated = await updateProject(projectId, { archived });
      if (archived && activeProjectId === projectId) {
        const fallback =
          allProjects.find((p) => p.id === 'default' && p.id !== projectId)?.id ??
          allProjects.find((p) => !p.archived && p.id !== projectId)?.id ??
          'default';
        setActiveProjectId(fallback);
      }
      return updated;
    },
    [updateProject, activeProjectId, allProjects, setActiveProjectId]
  );

  const pinProject = useCallback(
    async (projectId: string, pinned: boolean): Promise<ProjectSummary> => {
      return updateProject(projectId, { pinned });
    },
    [updateProject]
  );

  const deleteProject = useCallback(
    async (projectId: string): Promise<void> => {
      await api.deleteWorkspaceProject(projectId);
      setAnnotations((prev) => prev.filter((a) => a.project_id !== projectId));
      setAllProjects((prev) => {
        const remaining = prev.filter((p) => p.id !== projectId);
        if (activeProjectId === projectId) {
          const fallback =
            remaining.find((p) => p.id === 'default')?.id ??
            remaining.find((p) => !p.archived)?.id ??
            remaining[0]?.id ??
            'default';
          setActiveProjectId(fallback);
        }
        return remaining;
      });
    },
    [activeProjectId, setActiveProjectId]
  );

  const createAnnotation = useCallback(
    async (body: AnnotationCreateRequest): Promise<AnnotationItem> => {
      const created = await api.createWorkspaceAnnotation(body);
      setAnnotations((prev) => [created, ...prev]);
      setAllProjects((prev) =>
        prev.map((p) =>
          p.id === created.project_id
            ? { ...p, note_count: p.note_count + 1, updated_at: created.updated_at }
            : p
        )
      );
      return created;
    },
    []
  );

  const updateAnnotation = useCallback(
    async (annotationId: string, body: AnnotationUpdateRequest): Promise<AnnotationItem> => {
      const existing = annotations.find((a) => a.id === annotationId);
      const updated = await api.updateWorkspaceAnnotation(annotationId, body);
      setAnnotations((prev) => prev.map((a) => (a.id === annotationId ? updated : a)));
      if (existing && existing.project_id !== updated.project_id) {
        setAllProjects((prev) =>
          prev.map((p) => {
            if (p.id === existing.project_id) {
              return { ...p, note_count: Math.max(0, p.note_count - 1) };
            }
            if (p.id === updated.project_id) {
              return { ...p, note_count: p.note_count + 1, updated_at: updated.updated_at };
            }
            return p;
          })
        );
      }
      return updated;
    },
    [annotations]
  );

  const deleteAnnotation = useCallback(
    async (annotationId: string): Promise<void> => {
      const existing = annotations.find((a) => a.id === annotationId);
      await api.deleteWorkspaceAnnotation(annotationId);
      setAnnotations((prev) => prev.filter((a) => a.id !== annotationId));
      if (existing) {
        setAllProjects((prev) =>
          prev.map((p) =>
            p.id === existing.project_id
              ? { ...p, note_count: Math.max(0, p.note_count - 1) }
              : p
          )
        );
      }
    },
    [annotations]
  );

  const exportProject = useCallback(
    (projectId: string, format: 'markdown' | 'json'): Promise<WorkspaceExportResponse> => {
      return api.exportWorkspaceProject(projectId, format);
    },
    []
  );

  const projects = useMemo(
    () => allProjects.filter((p) => !p.archived),
    [allProjects]
  );

  const archivedProjects = useMemo(
    () => allProjects.filter((p) => Boolean(p.archived)),
    [allProjects]
  );

  const activeProject = useMemo(
    () =>
      allProjects.find((p) => p.id === activeProjectId) ??
      projects[0] ??
      allProjects[0] ??
      null,
    [allProjects, projects, activeProjectId]
  );

  const activeProjectAnnotations = useMemo(
    () => annotations.filter((a) => a.project_id === activeProjectId),
    [annotations, activeProjectId]
  );

  const getAnnotationsForTarget = useCallback(
    (
      kind: 'article' | 'case',
      lawPath?: string | null,
      file?: string | null,
      caseId?: string | null
    ): AnnotationItem[] => {
      return activeProjectAnnotations.filter((a) => {
        if (a.target_kind !== kind) return false;
        if (kind === 'article') {
          return a.law_path === lawPath && a.file === file;
        }
        return a.case_id === caseId;
      });
    },
    [activeProjectAnnotations]
  );

  return {
    projects,
    allProjects,
    archivedProjects,
    annotations,
    activeProjectAnnotations,
    activeProjectId,
    activeProject,
    totalNoteCount: annotations.length,
    loading,
    error,
    setActiveProjectId,
    refresh,
    createProject,
    updateProject,
    duplicateProject,
    archiveProject,
    pinProject,
    deleteProject,
    createAnnotation,
    updateAnnotation,
    deleteAnnotation,
    exportProject,
    getAnnotationsForTarget,
  };
}
