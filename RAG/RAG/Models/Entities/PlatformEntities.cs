namespace RAG.Models.Entities;

/// <summary>
/// 使用者的應用程式權杖（Personal Access Token）：給使用者自己的 AI / 外部服務呼叫 API。
/// 只存雜湊；明文只在建立時回傳一次。權杖只能做 <see cref="Scopes"/> 列出的事，且不能直接寫入知識庫。
/// </summary>
public class ApiToken
{
    public int ID { get; set; }

    public int UserID { get; set; }

    public string Name { get; set; } = string.Empty;

    /// <summary>
    /// 明文的前幾碼，僅供使用者辨識是哪一把（不足以還原權杖）
    /// </summary>
    public string TokenPrefix { get; set; } = string.Empty;

    /// <summary>
    /// SHA-256（十六進位）；權杖是 256 位元亂數，不需要加鹽或慢雜湊
    /// </summary>
    public string TokenHash { get; set; } = string.Empty;

    /// <summary>
    /// 以逗號分隔的權限範圍（見 ApiTokenScopes）
    /// </summary>
    public string Scopes { get; set; } = string.Empty;

    /// <summary>
    /// 以逗號分隔的可用 Space 編號；null 表示使用者所有的 Space
    /// </summary>
    public string? SpaceIDs { get; set; }

    public DateTime CreateAt { get; set; }

    public DateTime? ExpiresAt { get; set; }

    public DateTime? LastUsedAt { get; set; }

    public DateTime? RevokedAt { get; set; }

    public virtual UserCache User { get; set; } = null!;
}

public static class DraftStatus
{
    public const string Pending = "Pending";

    /// <summary>
    /// 有一個請求正在接受這筆草稿（寫入知識庫與向量中）。用來擋住連點 / 重複請求，避免產生兩筆知識
    /// </summary>
    public const string Accepting = "Accepting";
    public const string Accepted = "Accepted";
    public const string Rejected = "Rejected";

    /// <summary>可以查詢的狀態（Accepting 是內部的處理中狀態，不對外）</summary>
    public static readonly IReadOnlyList<string> All = new[] { Pending, Accepted, Rejected };
}

/// <summary>
/// 暫存區的草稿：還沒有 embedding，也不在向量資料庫裡。使用者審查並接受後才會成為正式知識。
/// 草稿屬於建立它的使用者與 Space，同一個 Space 的其他成員看不到。
/// </summary>
public class KnowledgeDraft
{
    public int ID { get; set; }

    public int SpaceID { get; set; }

    public int UserID { get; set; }

    public string Question { get; set; } = string.Empty;

    public string Answer { get; set; } = string.Empty;

    public int? QaItemTypeID { get; set; }

    /// <summary>
    /// 來源：權杖名稱，或 web（使用者自己在前端建立）
    /// </summary>
    public string Source { get; set; } = string.Empty;

    /// <summary>
    /// 來源端自己的識別（例如筆記編號、網址），供對方對應回去
    /// </summary>
    public string? SourceRef { get; set; }

    /// <summary>
    /// 問題與答案的 SHA-256，用於避免同一份內容重複進入暫存區
    /// </summary>
    public string ContentHash { get; set; } = string.Empty;

    public string Status { get; set; } = DraftStatus.Pending;

    public int? AcceptedQuestionID { get; set; }

    /// <summary>
    /// 由哪一篇 Workspace 筆記整理出來；筆記被刪除時變成 null（草稿與已索引內容都不受影響）
    /// </summary>
    public int? NoteID { get; set; }

    public DateTime CreateAt { get; set; }

    public DateTime? ReviewedAt { get; set; }

    /// <summary>
    /// 樂觀並行控制：每次狀態變更都換新值，兩個請求同時改同一筆時，只有一個會成功
    /// </summary>
    public string Version { get; set; } = Guid.NewGuid().ToString("N");

    public virtual Space Space { get; set; } = null!;

    public virtual UserCache User { get; set; } = null!;

    public virtual WorkspaceNote? Note { get; set; }
}

/// <summary>
/// Workspace（Space）內的 Markdown 筆記：只存原文，不會被向量化，也不是知識庫。
/// 要成為可檢索的知識，必須由使用者從筆記建立 Q&amp;A 草稿，再明確按下加入向量索引。
/// </summary>
public class WorkspaceNote
{
    public int ID { get; set; }

    public int SpaceID { get; set; }

    /// <summary>
    /// 建立者；筆記屬於 Space，有該 Space 權限的成員都能讀寫
    /// </summary>
    public int UserID { get; set; }

    public string Title { get; set; } = string.Empty;

    /// <summary>
    /// Markdown 原文，一字不改（保留換行與縮排）
    /// </summary>
    public string Content { get; set; } = string.Empty;

    /// <summary>
    /// 呼叫端自訂的固定識別（例如 skill 專案路徑）；同一個 Space 內唯一，改標題也找得到同一篇
    /// </summary>
    public string? SourceKey { get; set; }

    /// <summary>
    /// 標題與內文的 SHA-256，用於避免同一份內容重送後產生第二篇
    /// </summary>
    public string ContentHash { get; set; } = string.Empty;

    public DateTime CreateAt { get; set; }

    public DateTime UpdateAt { get; set; }

    /// <summary>
    /// 所在的資料夾（像書籤：一篇筆記放在一個資料夾裡）；null 表示在最上層。資料夾被刪除時筆記會移到上一層，不會被刪除
    /// </summary>
    public int? FolderID { get; set; }

    /// <summary>
    /// 正式版號：建立時為 1，只有使用者儲存（或套用暫存版本）時才加 1。自動更新（Hook）不會改變它
    /// </summary>
    public int Revision { get; set; } = 1;

    /// <summary>
    /// 樂觀並行控制（正式版）：每次正式變更換新值；使用者儲存必須帶上讀到的版本，過期的版本會得到 409。
    /// 暫存版本的寫入不會改變它，所以自動更新永遠不會讓使用者的儲存失敗
    /// </summary>
    public string Version { get; set; } = Guid.NewGuid().ToString("N");

    /// <summary>
    /// 暫存版本的標題；null 表示目前沒有暫存版本。每篇筆記最多一份，再次自動更新是覆寫，不是新增
    /// </summary>
    public string? PendingTitle { get; set; }

    public string? PendingContent { get; set; }

    /// <summary>
    /// 寫入暫存版本的來源：權杖名稱，或 web
    /// </summary>
    public string? PendingSource { get; set; }

    /// <summary>
    /// 寫入暫存版本時，正式版號是多少（正式版之後被使用者改過，這個數字會落後於 Revision）
    /// </summary>
    public int? PendingBaseRevision { get; set; }

    /// <summary>
    /// 暫存版本被覆寫的次數（套用或捨棄後歸零）；讓自動更新的呼叫端與使用者看得出它更新過幾次
    /// </summary>
    public int PendingSequence { get; set; }

    public DateTime? PendingUpdateAt { get; set; }

    public virtual Space Space { get; set; } = null!;

    public virtual UserCache User { get; set; } = null!;
}

/// <summary>
/// 筆記的版本歷史（像 Git 的 commit）：每次成為正式版（建立、使用者儲存、套用 Draft、還原舊版）就留一份快照，之後可以往回看、比較、還原。
/// 只增不改；超過保留上限的最舊版本才會被清掉。Draft（暫存版本）還不是正式版，不在歷史裡
/// </summary>
public class WorkspaceNoteRevision
{
    public int ID { get; set; }

    public int NoteID { get; set; }

    public int SpaceID { get; set; }

    /// <summary>
    /// 當時的正式版號（同一篇筆記內唯一）
    /// </summary>
    public int Revision { get; set; }

    public string Title { get; set; } = string.Empty;

    public string Content { get; set; } = string.Empty;

    /// <summary>
    /// 誰讓它成為正式版：web（使用者自己儲存），或套用的 Draft 是哪個來源（權杖名稱）寫的
    /// </summary>
    public string Source { get; set; } = string.Empty;

    /// <summary>
    /// create 建立 · edit 使用者儲存 · apply 套用 Draft · restore 還原舊版 · baseline 升級前就存在的版本
    /// </summary>
    public string Kind { get; set; } = string.Empty;

    public DateTime CreateAt { get; set; }

    public virtual WorkspaceNote Note { get; set; } = null!;
}

/// <summary>
/// 筆記資料夾：每個 Space 一棵樹，資料夾裡可以再有資料夾（深度有上限）。
/// 同一個上層底下的名稱不重複（不分大小寫）
/// </summary>
public class NoteFolder
{
    public int ID { get; set; }

    public int SpaceID { get; set; }

    /// <summary>
    /// 上層資料夾；null 表示在最上層
    /// </summary>
    public int? ParentID { get; set; }

    public string Name { get; set; } = string.Empty;

    public DateTime CreateAt { get; set; }

    public virtual Space Space { get; set; } = null!;
}

/// <summary>
/// 筆記標籤（像 Notion 的多選屬性、或書籤的分類，例如「後端」「前端」）：屬於 Space，名稱在 Space 內唯一（不分大小寫）。
/// 打字即可建立，一篇筆記可以有多個標籤
/// </summary>
public class NoteTag
{
    public int ID { get; set; }

    public int SpaceID { get; set; }

    public string Name { get; set; } = string.Empty;

    /// <summary>
    /// 顯示顏色（預先定義的名稱，例如 blue、green）；null 表示預設色
    /// </summary>
    public string? Color { get; set; }

    public DateTime CreateAt { get; set; }

    public virtual Space Space { get; set; } = null!;
}

public class NoteTagLink
{
    public int NoteID { get; set; }

    public int TagID { get; set; }

    public virtual WorkspaceNote Note { get; set; } = null!;

    public virtual NoteTag Tag { get; set; } = null!;
}

/// <summary>
/// 內文裡的筆記引用（<c>[[#12|顯示文字]]</c>）：來源筆記引用了目標筆記。由儲存正式內容時依內文重新計算，
/// 用來顯示「引用了誰」與「被誰引用」（反向連結）
/// </summary>
public class NoteLink
{
    public int SourceNoteID { get; set; }

    public int TargetNoteID { get; set; }

    public DateTime CreateAt { get; set; }

    public virtual WorkspaceNote Source { get; set; } = null!;

    public virtual WorkspaceNote Target { get; set; } = null!;
}

/// <summary>
/// 筆記關聯（像 Notion 的雙向 Relation）：兩篇筆記互相關聯，各自都看得到對方。
/// 一組關係只存一列，編號小的放 <see cref="NoteLowID"/>，所以 A→B 與 B→A 是同一筆，不會重複
/// </summary>
public class NoteRelation
{
    public int NoteLowID { get; set; }

    public int NoteHighID { get; set; }

    public DateTime CreateAt { get; set; }

    public virtual WorkspaceNote NoteLow { get; set; } = null!;

    public virtual WorkspaceNote NoteHigh { get; set; } = null!;
}

public static class DeliveryStatus
{
    public const string Pending = "Pending";
    public const string Succeeded = "Succeeded";

    /// <summary>重試次數用完或遇到不可重試的錯誤；可以由使用者手動重送</summary>
    public const string Dead = "Dead";
}

/// <summary>
/// 使用者設定的 webhook：事件發生時，系統以簽章的 HTTPS 請求通知這個網址，讓使用者把功能接到自己的服務
/// </summary>
public class Webhook
{
    public int ID { get; set; }

    public int UserID { get; set; }

    public string Name { get; set; } = string.Empty;

    /// <summary>只接受 https</summary>
    public string Url { get; set; } = string.Empty;

    /// <summary>簽章用的密鑰，以 AES-GCM 加密後儲存；明文只在建立時回傳一次</summary>
    public string SecretProtected { get; set; } = string.Empty;

    /// <summary>以逗號分隔的訂閱事件</summary>
    public string Events { get; set; } = string.Empty;

    public bool IsActive { get; set; } = true;

    /// <summary>連續失敗（重試用完）的事件數；成功一次就歸零，達上限自動停用</summary>
    public int ConsecutiveFailures { get; set; }

    public string? DisabledReason { get; set; }

    public DateTime CreateAt { get; set; }

    public virtual UserCache User { get; set; } = null!;
}

/// <summary>
/// 一次事件通知（outbox）：先寫進資料庫，再由背景程式送出；失敗會依退避時間重試，重試用完標記 Dead，可手動重送
/// </summary>
public class WebhookDelivery
{
    public int ID { get; set; }

    public int WebhookID { get; set; }

    /// <summary>事件編號（也是請求的 X-RAG-Delivery 以外的 payload.id）；對方可用它去重</summary>
    public string EventID { get; set; } = string.Empty;

    public string Event { get; set; } = string.Empty;

    public string Payload { get; set; } = string.Empty;

    public string Status { get; set; } = DeliveryStatus.Pending;

    public int Attempts { get; set; }

    public DateTime? NextAttemptAt { get; set; }

    public int? LastStatusCode { get; set; }

    public string? LastError { get; set; }

    public DateTime CreateAt { get; set; }

    public DateTime? DeliveredAt { get; set; }

    public virtual Webhook Webhook { get; set; } = null!;
}
