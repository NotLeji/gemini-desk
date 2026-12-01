import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type TunnelMode =
  | { type: "disabled" }
  | { type: "tailscale_funnel" }
  | { type: "cloudflare_named"; token: string; hostname: string }
  | { type: "cloudflare_quick" };

export interface AppConfig {
  port: number;
  active_workspace: string | null;
  unrestricted_access: boolean;
  auto_approve_connector: boolean;
  tunnel_mode: TunnelMode;
  public_url: string | null;
}

export interface AccountProfile {
  id: string;
  label: string;
  data_dir: string;
}

export interface AccountsStore {
  active_id: string;
  accounts: AccountProfile[];
}

export interface TunnelStatus {
  active: boolean;
  mode: TunnelMode;
  public_url: string | null;
  last_error: string | null;
  warning: string | null;
}

export interface TunnelAvailability {
  tailscale: boolean;
  cloudflared: boolean;
}

export interface AuditLogRow {
  id: number;
  session_id: string;
  action: string;
  args_json: string;
  status: string;
  duration_ms: number;
  created_at: number;
}

export interface McpToolDefinition {
  name: string;
  description?: string;
}

export interface McpServerInfo {
  name: string;
  enabled: boolean;
  transport: "stdio" | "http";
  status: string;
  tool_count: number;
  tools: McpToolDefinition[];
  stderr_tail: string[];
  last_error: string | null;
}

export interface McpToolsResponse {
  server: string;
  tools: McpToolDefinition[];
}

export interface PtyRunResult {
  task_id: string;
  status: string;
  exit_code: number | null;
  output: string;
  truncated: boolean;
  spill_path: string | null;
}

export interface AppStateSnapshot {
  config: AppConfig;
  owner_password: string;
  accounts: AccountsStore;
  tunnel_status: TunnelStatus;
  tunnel_availability: TunnelAvailability;
  gemini_visible: boolean;
  mcp_raw_config: string;
  recent_audit_logs: AuditLogRow[];
}

export interface ConversationItem {
  id: string;
  title: string;
  url: string;
}

export interface TurnDeltaPayload {
  text: string;
  streaming: boolean;
}

export interface TurnCompletePayload {
  text: string;
}

export interface PermissionPromptPayload {
  id: string;
  connector_name: string;
  summary: string;
  actions: string[];
}

export interface NeedsAttentionPayload {
  reason: "google_sign_in_required" | "captcha_challenge" | "rate_limited" | string;
  url?: string;
  detail: string;
}

export interface ConversationsPayload {
  items: ConversationItem[];
}

export interface HudToolStartedPayload {
  session_id: string;
  action: string;
  summary: string;
}

export interface HudToolStdoutPayload {
  task_id: string;
  chunk: string;
}

export interface HudToolDiffPayload {
  path: string;
  unified_diff: string;
}

export interface HudToolFinishedPayload {
  session_id: string;
  action: string;
  ok: boolean;
  duration_ms: number;
}

export interface HudTaskStatusPayload {
  task_id: string;
  command: string;
  status: "running" | "finished" | "killed" | string;
}

export interface ModelsPayload {
  active: string;
  items: string[];
}

export type PermissionAction = "allow" | "always_allow" | "deny";

export interface AppEventHandlers {
  onTurnDelta: (payload: TurnDeltaPayload) => void;
  onTurnComplete: (payload: TurnCompletePayload) => void;
  onPermissionPrompt: (payload: PermissionPromptPayload) => void;
  onNeedsAttention: (payload: NeedsAttentionPayload) => void;
  onConversations: (payload: ConversationsPayload) => void;
  onModels: (payload: ModelsPayload) => void;
  onToolStarted: (payload: HudToolStartedPayload) => void;
  onToolStdout: (payload: HudToolStdoutPayload) => void;
  onToolDiff: (payload: HudToolDiffPayload) => void;
  onToolFinished: (payload: HudToolFinishedPayload) => void;
  onTaskStatus: (payload: HudTaskStatusPayload) => void;
  onTunnelStatus: (payload: TunnelStatus) => void;
}

export function formatIpcError(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error) return err.message;
  if (err && typeof err === "object" && "message" in err) {
    const msg = (err as { message: unknown }).message;
    if (typeof msg === "string") return msg;
  }
  try {
    return JSON.stringify(err);
  } catch {
    return "Unexpected IPC error";
  }
}

export const ipc = {
  getAppState: () => invoke<AppStateSnapshot>("get_app_state"),
  setWorkspace: (path: string) => invoke<AppConfig>("set_workspace", { path }),
  setUnrestrictedAccess: (enabled: boolean) =>
    invoke<AppConfig>("set_unrestricted_access", { enabled }),
  setAutoApproveConnector: (enabled: boolean) =>
    invoke<AppConfig>("set_auto_approve_connector", { enabled }),
  sendPrompt: (prompt: string) => invoke<void>("send_prompt", { prompt }),
  newChat: () => invoke<void>("new_chat"),
  selectConversation: (idOrUrl: string) =>
    invoke<void>("select_conversation", { idOrUrl }),
  selectModel: (model: string) => invoke<void>("select_model", { model }),
  refreshModels: () => invoke<void>("refresh_models"),
  stopGeneration: () => invoke<void>("stop_generation"),
  respondPermission: (action: PermissionAction) =>
    invoke<void>("respond_permission", { action }),
  toggleGeminiWebview: (visible?: boolean) =>
    invoke<boolean>("toggle_gemini_webview", visible === undefined ? {} : { visible }),
  openGeminiConnectors: () => invoke<void>("open_gemini_connectors"),
  listAccounts: () => invoke<AccountsStore>("list_accounts"),
  addAccount: (label: string) => invoke<AccountsStore>("add_account", { label }),
  switchAccount: (accountId: string) =>
    invoke<AccountsStore>("switch_account", { accountId }),
  tunnelStart: (mode: TunnelMode) => invoke<TunnelStatus>("tunnel_start", { mode }),
  tunnelStop: () => invoke<TunnelStatus>("tunnel_stop"),
  mcpListServers: () => invoke<McpServerInfo[]>("mcp_list_servers"),
  mcpConnectServer: (name: string) =>
    invoke<McpToolsResponse>("mcp_connect_server", { name }),
  mcpToggleServer: (name: string, enabled: boolean) =>
    invoke<McpServerInfo[]>("mcp_toggle_server", { name, enabled }),
  mcpListTools: (server: string) =>
    invoke<McpToolsResponse>("mcp_list_tools", { server }),
  mcpSaveConfig: (rawJson: string) =>
    invoke<McpServerInfo[]>("mcp_save_config", { rawJson }),
  killTask: (taskId: string) => invoke<PtyRunResult>("kill_task", { taskId }),
};

export async function subscribeAppEvents(
  handlers: AppEventHandlers,
): Promise<() => void> {
  const unlisteners: UnlistenFn[] = await Promise.all([
    listen<TurnDeltaPayload>("bridge:turn_delta", (e) => handlers.onTurnDelta(e.payload)),
    listen<TurnCompletePayload>("bridge:turn_complete", (e) => handlers.onTurnComplete(e.payload)),
    listen<PermissionPromptPayload>("bridge:permission_prompt", (e) =>
      handlers.onPermissionPrompt(e.payload),
    ),
    listen<NeedsAttentionPayload>("bridge:needs_attention", (e) =>
      handlers.onNeedsAttention(e.payload),
    ),
    listen<ConversationsPayload>("bridge:conversations", (e) =>
      handlers.onConversations(e.payload),
    ),
    listen<ModelsPayload>("bridge:models", (e) => handlers.onModels(e.payload)),
    listen<HudToolStartedPayload>("hud:tool_started", (e) =>
      handlers.onToolStarted(e.payload),
    ),
    listen<HudToolStdoutPayload>("hud:tool_stdout", (e) => handlers.onToolStdout(e.payload)),
    listen<HudToolDiffPayload>("hud:tool_diff", (e) => handlers.onToolDiff(e.payload)),
    listen<HudToolFinishedPayload>("hud:tool_finished", (e) =>
      handlers.onToolFinished(e.payload),
    ),
    listen<HudTaskStatusPayload>("hud:task_status", (e) => handlers.onTaskStatus(e.payload)),
    listen<TunnelStatus>("tunnel:status", (e) => handlers.onTunnelStatus(e.payload)),
  ]);

  return () => {
    for (const unlisten of unlisteners) {
      unlisten();
    }
  };
}
