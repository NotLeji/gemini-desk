import { create } from "zustand";
import {
  formatIpcError,
  ipc,
  subscribeAppEvents,
  type AccountsStore,
  type AppConfig,
  type AuditLogRow,
  type ConversationItem,
  type HudToolDiffPayload,
  type McpServerInfo,
  type NeedsAttentionPayload,
  type PermissionAction,
  type PermissionPromptPayload,
  type TunnelAvailability,
  type TunnelMode,
  type TunnelStatus,
} from "../lib/ipc";

export interface ChatTurn {
  id: string;
  role: "user" | "assistant";
  text: string;
  diffs: HudToolDiffPayload[];
}

export interface TimelineEntry {
  id: string;
  sessionId: string;
  action: string;
  summary: string;
  status: "running" | "ok" | "error";
  durationMs?: number;
}

export interface PtyStream {
  taskId: string;
  output: string;
  status: "running" | "finished" | "killed";
}

export type HudTab = "timeline" | "diffs" | "terminal" | "audit";
export type ActiveOverlay = "none" | "mcp" | "tunnel" | "settings";
export type SettingsCategory = "workspace" | "accounts" | "bridge";

interface AppStoreState {
  hydrated: boolean;
  errorBanner: string | null;
  config: AppConfig;
  ownerPassword: string;
  accounts: AccountsStore;
  tunnelStatus: TunnelStatus;
  tunnelAvailability: TunnelAvailability;
  geminiVisible: boolean;
  mcpRawConfig: string;
  mcpServers: McpServerInfo[];
  recentAuditLogs: AuditLogRow[];
  conversations: ConversationItem[];
  activeConversationId: string | null;
  activeModel: string;
  availableModels: string[];
  turns: ChatTurn[];
  streamingText: string;
  isStreaming: boolean;
  activeTurnDiffs: HudToolDiffPayload[];
  permissionPrompt: PermissionPromptPayload | null;
  attention: NeedsAttentionPayload | null;
  timeline: TimelineEntry[];
  ptyStreams: Record<string, PtyStream>;
  selectedTaskId: string | null;
  diffs: HudToolDiffPayload[];
  sidebarOpen: boolean;
  sidebarWidth: number;
  hudOpen: boolean;
  hudWidth: number;
  hudTab: HudTab;
  activeOverlay: ActiveOverlay;
  settingsCategory: SettingsCategory;

  init: () => Promise<() => void>;
  clearError: () => void;
  dismissAttention: () => void;
  setError: (msg: string) => void;
  setSidebarOpen: (open: boolean) => void;
  setSidebarWidth: (width: number) => void;
  setHudOpen: (open: boolean) => void;
  setHudWidth: (width: number) => void;
  setHudTab: (tab: HudTab) => void;
  setActiveOverlay: (overlay: ActiveOverlay, settingsCategory?: SettingsCategory) => void;
  setSelectedTaskId: (taskId: string | null) => void;

  sendPrompt: (prompt: string) => Promise<void>;
  newChat: () => Promise<void>;
  selectConversation: (item: ConversationItem) => Promise<void>;
  selectModel: (model: string) => Promise<void>;
  refreshModels: () => Promise<void>;
  stopGeneration: () => Promise<void>;
  respondPermission: (action: PermissionAction) => Promise<void>;
  toggleGeminiWebview: (visible?: boolean) => Promise<void>;
  openGeminiConnectors: () => Promise<void>;

  setWorkspace: (path: string) => Promise<void>;
  setUnrestrictedAccess: (enabled: boolean) => Promise<void>;
  setAutoApproveConnector: (enabled: boolean) => Promise<void>;
  addAccount: (label: string) => Promise<void>;
  switchAccount: (accountId: string) => Promise<void>;

  startTunnel: (mode: TunnelMode) => Promise<void>;
  stopTunnel: () => Promise<void>;

  refreshMcpServers: () => Promise<void>;
  connectMcpServer: (name: string) => Promise<void>;
  toggleMcpServer: (name: string, enabled: boolean) => Promise<void>;
  saveMcpConfig: (rawJson: string) => Promise<void>;
  killTask: (taskId: string) => Promise<void>;
}

const DEFAULT_CONFIG: AppConfig = {
  port: 7676,
  active_workspace: null,
  unrestricted_access: false,
  auto_approve_connector: false,
  tunnel_mode: { type: "disabled" },
  public_url: null,
};

let seq = 0;
const nextId = (prefix: string) => `${prefix}-${++seq}`;

export const useAppStore = create<AppStoreState>((set) => ({
  hydrated: false,
  errorBanner: null,
  config: DEFAULT_CONFIG,
  ownerPassword: "",
  accounts: { active_id: "default", accounts: [] },
  tunnelStatus: {
    active: false,
    mode: { type: "disabled" },
    public_url: null,
    last_error: null,
    warning: null,
  },
  tunnelAvailability: { tailscale: false, cloudflared: false },
  geminiVisible: false,
  mcpRawConfig: "{\n  \"mcpServers\": {}\n}",
  mcpServers: [],
  recentAuditLogs: [],
  conversations: [],
  activeConversationId: null,
  activeModel: "",
  availableModels: [],
  turns: [],
  streamingText: "",
  isStreaming: false,
  activeTurnDiffs: [],
  permissionPrompt: null,
  attention: null,
  timeline: [],
  ptyStreams: {},
  selectedTaskId: null,
  diffs: [],
  sidebarOpen: true,
  sidebarWidth: 248,
  hudOpen: true,
  hudWidth: 380,
  hudTab: "timeline",
  activeOverlay: "none",
  settingsCategory: "workspace",

  clearError: () => set({ errorBanner: null }),
  dismissAttention: () => set({ attention: null }),
  setError: (msg) => set({ errorBanner: msg }),
  setSidebarOpen: (sidebarOpen) => set({ sidebarOpen }),
  setSidebarWidth: (width) =>
    set({ sidebarWidth: Math.min(380, Math.max(180, Math.round(width))) }),
  setHudOpen: (hudOpen) => set({ hudOpen }),
  setHudWidth: (width) =>
    set({ hudWidth: Math.min(600, Math.max(260, Math.round(width))) }),
  setHudTab: (hudTab) => set({ hudTab, hudOpen: true }),
  setActiveOverlay: (activeOverlay, settingsCategory) =>
    set((s) => ({
      activeOverlay,
      settingsCategory: settingsCategory ?? s.settingsCategory,
    })),
  setSelectedTaskId: (selectedTaskId) => set({ selectedTaskId }),

  init: async () => {
    const unlisten = await subscribeAppEvents({
      onTurnDelta: ({ text, streaming }) =>
        set({ streamingText: text, isStreaming: streaming }),
      onTurnComplete: ({ text }) =>
        set((s) => {
          const finalText = text || s.streamingText;
          if (!finalText && s.activeTurnDiffs.length === 0) {
            return { isStreaming: false, streamingText: "" };
          }
          const last = s.turns[s.turns.length - 1];
          if (last && last.role === "assistant" && last.text === finalText && s.activeTurnDiffs.length === 0) {
            return { isStreaming: false, streamingText: "" };
          }
          return {
            turns: [
              ...s.turns,
              {
                id: nextId("assistant"),
                role: "assistant",
                text: finalText,
                diffs: s.activeTurnDiffs,
              },
            ],
            streamingText: "",
            isStreaming: false,
            activeTurnDiffs: [],
          };
        }),
      onPermissionPrompt: (permissionPrompt) => set({ permissionPrompt }),
      onNeedsAttention: (attention) =>
        set({ attention: attention.reason === "cleared" ? null : attention }),
      onConversations: ({ items }) => set({ conversations: items }),
      onModels: ({ active, items }) =>
        set((s) => ({
          activeModel: active || s.activeModel,
          availableModels: items.length > 0 ? items : s.availableModels,
        })),
      onToolStarted: ({ session_id, action, summary }) =>
        set((s) => ({
          timeline: [
            ...s.timeline.slice(-119),
            {
              id: nextId("tl"),
              sessionId: session_id,
              action,
              summary,
              status: "running",
            },
          ],
          hudOpen: true,
        })),
      onToolStdout: ({ task_id, chunk }) =>
        set((s) => {
          const prev = s.ptyStreams[task_id] ?? {
            taskId: task_id,
            output: "",
            status: "running" as const,
          };
          return {
            ptyStreams: {
              ...s.ptyStreams,
              [task_id]: {
                ...prev,
                output: (prev.output + chunk).slice(-32768),
              },
            },
            selectedTaskId: s.selectedTaskId ?? task_id,
          };
        }),
      onToolDiff: (diff) =>
        set((s) => ({
          diffs: [...s.diffs.slice(-49), diff],
          activeTurnDiffs: [...s.activeTurnDiffs, diff],
        })),
      onToolFinished: ({ session_id, action, ok, duration_ms }) =>
        set((s) => {
          const idx = [...s.timeline]
            .reverse()
            .findIndex(
              (item) =>
                item.sessionId === session_id &&
                item.action === action &&
                item.status === "running",
            );
          const nextTimeline = [...s.timeline];
          if (idx >= 0) {
            const realIdx = nextTimeline.length - 1 - idx;
            nextTimeline[realIdx] = {
              ...nextTimeline[realIdx],
              status: ok ? "ok" : "error",
              durationMs: duration_ms,
            };
          }
          return { timeline: nextTimeline };
        }),
      onTaskStatus: ({ task_id, command, status }) =>
        set((s) => {
          const prev = s.ptyStreams[task_id] ?? {
            taskId: task_id,
            output: command ? `$ ${command}\n` : "",
            status: "running" as const,
          };
          const normalized =
            status === "killed"
              ? ("killed" as const)
              : status === "finished"
                ? ("finished" as const)
                : ("running" as const);
          return {
            ptyStreams: {
              ...s.ptyStreams,
              [task_id]: { ...prev, status: normalized },
            },
            selectedTaskId:
              normalized === "running" ? task_id : s.selectedTaskId ?? task_id,
          };
        }),
      onTunnelStatus: (tunnelStatus) => set({ tunnelStatus }),
    });

    try {
      const [snapshot, servers] = await Promise.all([
        ipc.getAppState(),
        ipc.mcpListServers(),
      ]);
      set({
        hydrated: true,
        config: snapshot.config,
        ownerPassword: snapshot.owner_password,
        accounts: snapshot.accounts,
        tunnelStatus: snapshot.tunnel_status,
        tunnelAvailability: snapshot.tunnel_availability,
        geminiVisible: snapshot.gemini_visible,
        mcpRawConfig: snapshot.mcp_raw_config,
        recentAuditLogs: snapshot.recent_audit_logs,
        mcpServers: servers,
      });
    } catch (err) {
      set({ hydrated: true, errorBanner: formatIpcError(err) });
    }

    return unlisten;
  },

  sendPrompt: async (prompt) => {
    const clean = prompt.trim();
    if (!clean) return;
    set((s) => ({
      errorBanner: null,
      turns: [...s.turns, { id: nextId("user"), role: "user", text: clean, diffs: [] }],
      isStreaming: true,
      streamingText: "",
      activeTurnDiffs: [],
    }));
    try {
      await ipc.sendPrompt(clean);
    } catch (err) {
      set({ isStreaming: false, errorBanner: formatIpcError(err) });
    }
  },

  newChat: async () => {
    set({
      errorBanner: null,
      activeConversationId: null,
      turns: [],
      streamingText: "",
      isStreaming: false,
      activeTurnDiffs: [],
      permissionPrompt: null,
    });
    try {
      await ipc.newChat();
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  selectConversation: async (item) => {
    set({
      errorBanner: null,
      activeConversationId: item.id,
      turns: [],
      streamingText: "",
      isStreaming: false,
      permissionPrompt: null,
    });
    try {
      await ipc.selectConversation(item.url || item.id);
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  selectModel: async (model) => {
    set({ activeModel: model, errorBanner: null });
    try {
      await ipc.selectModel(model);
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  refreshModels: async () => {
    try {
      await ipc.refreshModels();
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  stopGeneration: async () => {
    try {
      await ipc.stopGeneration();
      set({ isStreaming: false });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  respondPermission: async (action) => {
    set({ permissionPrompt: null });
    try {
      await ipc.respondPermission(action);
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  toggleGeminiWebview: async (visible) => {
    try {
      const next = await ipc.toggleGeminiWebview(visible);
      set({ geminiVisible: next });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  openGeminiConnectors: async () => {
    try {
      await ipc.openGeminiConnectors();
      set({ geminiVisible: true });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  setWorkspace: async (path) => {
    try {
      const config = await ipc.setWorkspace(path);
      set({ config, errorBanner: null });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  setUnrestrictedAccess: async (enabled) => {
    try {
      const config = await ipc.setUnrestrictedAccess(enabled);
      set({ config, errorBanner: null });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  setAutoApproveConnector: async (enabled) => {
    try {
      const config = await ipc.setAutoApproveConnector(enabled);
      set({ config, errorBanner: null });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  addAccount: async (label) => {
    try {
      const accounts = await ipc.addAccount(label);
      set({ accounts, errorBanner: null });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  switchAccount: async (accountId) => {
    try {
      const accounts = await ipc.switchAccount(accountId);
      set({ accounts, conversations: [], turns: [], errorBanner: null });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  startTunnel: async (mode) => {
    try {
      const tunnelStatus = await ipc.tunnelStart(mode);
      set((s) => ({
        tunnelStatus,
        config: {
          ...s.config,
          tunnel_mode: tunnelStatus.mode,
          public_url: tunnelStatus.public_url,
        },
        errorBanner: null,
      }));
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  stopTunnel: async () => {
    try {
      const tunnelStatus = await ipc.tunnelStop();
      set((s) => ({
        tunnelStatus,
        config: {
          ...s.config,
          tunnel_mode: { type: "disabled" },
          public_url: null,
        },
        errorBanner: null,
      }));
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  refreshMcpServers: async () => {
    try {
      const [mcpServers, snapshot] = await Promise.all([
        ipc.mcpListServers(),
        ipc.getAppState(),
      ]);
      set({
        mcpServers,
        mcpRawConfig: snapshot.mcp_raw_config,
        recentAuditLogs: snapshot.recent_audit_logs,
      });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  connectMcpServer: async (name) => {
    let connectErr: string | null = null;
    try {
      await ipc.mcpConnectServer(name);
    } catch (err) {
      connectErr = formatIpcError(err);
    }
    try {
      const mcpServers = await ipc.mcpListServers();
      set({ mcpServers, errorBanner: connectErr });
    } catch (listErr) {
      set({ errorBanner: connectErr ?? formatIpcError(listErr) });
    }
  },

  toggleMcpServer: async (name, enabled) => {
    try {
      const mcpServers = await ipc.mcpToggleServer(name, enabled);
      set({ mcpServers, errorBanner: null });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  saveMcpConfig: async (rawJson) => {
    try {
      const mcpServers = await ipc.mcpSaveConfig(rawJson);
      set({ mcpServers, mcpRawConfig: rawJson, errorBanner: null });
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },

  killTask: async (taskId) => {
    try {
      await ipc.killTask(taskId);
      set((s) => ({
        ptyStreams: {
          ...s.ptyStreams,
          [taskId]: {
            ...(s.ptyStreams[taskId] ?? { taskId, output: "" }),
            status: "killed",
          },
        },
      }));
    } catch (err) {
      set({ errorBanner: formatIpcError(err) });
    }
  },
}));
