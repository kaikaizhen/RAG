using Microsoft.EntityFrameworkCore;

namespace RAG.Models.Entities;

/// <summary>
/// 開放平台（應用程式權杖、暫存區）的資料表設定；由 OnModelCreatingPartial 呼叫
/// </summary>
public partial class WenDaHubContext
{
    public virtual DbSet<ApiToken> ApiToken { get; set; }

    public virtual DbSet<KnowledgeDraft> KnowledgeDraft { get; set; }

    public virtual DbSet<WorkspaceNote> WorkspaceNote { get; set; }

    public virtual DbSet<WorkspaceNoteRevision> WorkspaceNoteRevision { get; set; }

    public virtual DbSet<NoteFolder> NoteFolder { get; set; }

    public virtual DbSet<NoteTag> NoteTag { get; set; }

    public virtual DbSet<NoteTagLink> NoteTagLink { get; set; }

    public virtual DbSet<NoteRelation> NoteRelation { get; set; }

    public virtual DbSet<NoteLink> NoteLink { get; set; }

    public virtual DbSet<Webhook> Webhook { get; set; }

    public virtual DbSet<WebhookDelivery> WebhookDelivery { get; set; }

    private static void ConfigurePlatform(ModelBuilder modelBuilder)
    {
        modelBuilder.Entity<ApiToken>(entity =>
        {
            entity.HasKey(e => e.ID).HasName("PRIMARY");
            entity.HasIndex(e => e.TokenHash, "ux_apitoken_hash").IsUnique();
            entity.HasIndex(e => e.UserID, "ix_apitoken_user");

            entity.Property(e => e.ID).HasColumnType("int(11)");
            entity.Property(e => e.UserID).HasColumnType("int(11)");
            entity.Property(e => e.Name).HasMaxLength(50).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.TokenPrefix).HasMaxLength(16);
            entity.Property(e => e.TokenHash).HasMaxLength(64);
            entity.Property(e => e.Scopes).HasMaxLength(200);
            entity.Property(e => e.SpaceIDs).HasMaxLength(200);
            entity.Property(e => e.CreateAt).HasColumnType("datetime");
            entity.Property(e => e.ExpiresAt).HasColumnType("datetime");
            entity.Property(e => e.LastUsedAt).HasColumnType("datetime");
            entity.Property(e => e.RevokedAt).HasColumnType("datetime");

            entity.HasOne(d => d.User).WithMany()
                .HasForeignKey(d => d.UserID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_apitoken_user");
        });

        modelBuilder.Entity<KnowledgeDraft>(entity =>
        {
            entity.HasKey(e => e.ID).HasName("PRIMARY");
            entity.HasIndex(e => new { e.SpaceID, e.UserID, e.Status }, "ix_draft_space_user_status");
            entity.HasIndex(e => new { e.SpaceID, e.UserID, e.ContentHash }, "ix_draft_hash");

            entity.Property(e => e.ID).HasColumnType("int(11)");
            entity.Property(e => e.SpaceID).HasColumnType("int(11)");
            entity.Property(e => e.UserID).HasColumnType("int(11)");
            entity.Property(e => e.QaItemTypeID).HasColumnType("int(11)");
            entity.Property(e => e.AcceptedQuestionID).HasColumnType("int(11)");
            entity.Property(e => e.NoteID).HasColumnType("int(11)");
            entity.Property(e => e.Question).HasColumnType("text").UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.Answer).HasColumnType("text").UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.Source).HasMaxLength(100).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.SourceRef).HasMaxLength(500).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.ContentHash).HasMaxLength(64);
            entity.Property(e => e.Status).HasMaxLength(20).HasDefaultValue(DraftStatus.Pending);
            entity.Property(e => e.CreateAt).HasColumnType("datetime");
            entity.Property(e => e.ReviewedAt).HasColumnType("datetime");
            entity.Property(e => e.Version).HasMaxLength(32).IsConcurrencyToken();

            entity.HasOne(d => d.Space).WithMany()
                .HasForeignKey(d => d.SpaceID)
                .OnDelete(DeleteBehavior.Restrict)
                .HasConstraintName("fk_draft_space");
            entity.HasOne(d => d.User).WithMany()
                .HasForeignKey(d => d.UserID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_draft_user");
            entity.HasOne(d => d.Note).WithMany()
                .HasForeignKey(d => d.NoteID)
                .OnDelete(DeleteBehavior.SetNull)
                .HasConstraintName("fk_draft_note");
            entity.HasIndex(e => e.NoteID, "ix_draft_note");
        });

        modelBuilder.Entity<WorkspaceNoteRevision>(entity =>
        {
            entity.HasKey(e => e.ID).HasName("PRIMARY");
            entity.HasIndex(e => new { e.NoteID, e.Revision }, "ux_noterev_note_rev").IsUnique();
            entity.Property(e => e.ID).HasColumnType("int(11)");
            entity.Property(e => e.NoteID).HasColumnType("int(11)");
            entity.Property(e => e.SpaceID).HasColumnType("int(11)");
            entity.Property(e => e.Revision).HasColumnType("int(11)");
            entity.Property(e => e.Title).HasMaxLength(200).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.Content).HasColumnType("mediumtext").UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.Source).HasMaxLength(100).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.Kind).HasMaxLength(20);
            entity.Property(e => e.CreateAt).HasColumnType("datetime");
            entity.HasOne(d => d.Note).WithMany()
                .HasForeignKey(d => d.NoteID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_noterev_note");
        });

        modelBuilder.Entity<WorkspaceNote>(entity =>
        {
            entity.HasKey(e => e.ID).HasName("PRIMARY");
            // 同一個 Space 內 SourceKey 唯一（NULL 不受限）；這是「重送不重複」的最後一道防線
            entity.HasIndex(e => new { e.SpaceID, e.SourceKey }, "ux_note_space_source").IsUnique();
            entity.HasIndex(e => new { e.SpaceID, e.ContentHash }, "ix_note_hash");
            entity.HasIndex(e => new { e.SpaceID, e.UpdateAt }, "ix_note_space_update");

            entity.Property(e => e.ID).HasColumnType("int(11)");
            entity.Property(e => e.SpaceID).HasColumnType("int(11)");
            entity.Property(e => e.UserID).HasColumnType("int(11)");
            entity.Property(e => e.Title).HasMaxLength(200).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.Content).HasColumnType("mediumtext").UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.SourceKey).HasMaxLength(200).UseCollation("utf8mb4_bin");
            entity.Property(e => e.ContentHash).HasMaxLength(64);
            entity.Property(e => e.CreateAt).HasColumnType("datetime");
            entity.Property(e => e.UpdateAt).HasColumnType("datetime");
            entity.Property(e => e.Version).HasMaxLength(32).IsConcurrencyToken();
            entity.Property(e => e.FolderID).HasColumnType("int(11)");
            entity.HasIndex(e => new { e.SpaceID, e.FolderID }, "ix_note_space_folder");
            entity.HasOne<NoteFolder>().WithMany()
                .HasForeignKey(d => d.FolderID)
                .OnDelete(DeleteBehavior.SetNull)
                .HasConstraintName("fk_note_folder");
            // 不能設 HasDefaultValue：EF 會把 0（尚未有正式版的暫存筆記）當成「沒填」而改用資料庫預設值 1。欄位本身的 DEFAULT 1 留在 migration 腳本
            entity.Property(e => e.Revision).HasColumnType("int(11)");
            entity.Property(e => e.PendingTitle).HasMaxLength(200).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.PendingContent).HasColumnType("mediumtext").UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.PendingSource).HasMaxLength(100).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.PendingBaseRevision).HasColumnType("int(11)");
            entity.Property(e => e.PendingSequence).HasColumnType("int(11)").HasDefaultValue(0);
            entity.Property(e => e.PendingUpdateAt).HasColumnType("datetime");

            entity.HasOne(d => d.Space).WithMany()
                .HasForeignKey(d => d.SpaceID)
                .OnDelete(DeleteBehavior.Restrict)
                .HasConstraintName("fk_note_space");
            entity.HasOne(d => d.User).WithMany()
                .HasForeignKey(d => d.UserID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_note_user");
        });

        modelBuilder.Entity<NoteFolder>(entity =>
        {
            entity.HasKey(e => e.ID).HasName("PRIMARY");
            entity.HasIndex(e => new { e.SpaceID, e.ParentID }, "ix_notefolder_space_parent");

            entity.Property(e => e.ID).HasColumnType("int(11)");
            entity.Property(e => e.SpaceID).HasColumnType("int(11)");
            entity.Property(e => e.ParentID).HasColumnType("int(11)");
            entity.Property(e => e.Name).HasMaxLength(100).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.CreateAt).HasColumnType("datetime");

            entity.HasOne(d => d.Space).WithMany()
                .HasForeignKey(d => d.SpaceID)
                .OnDelete(DeleteBehavior.Restrict)
                .HasConstraintName("fk_notefolder_space");
            entity.HasOne<NoteFolder>().WithMany()
                .HasForeignKey(d => d.ParentID)
                .OnDelete(DeleteBehavior.SetNull)
                .HasConstraintName("fk_notefolder_parent");
        });

        modelBuilder.Entity<NoteTag>(entity =>
        {
            entity.HasKey(e => e.ID).HasName("PRIMARY");
            // 名稱在 Space 內唯一，不分大小寫（utf8mb4_unicode_ci）
            entity.HasIndex(e => new { e.SpaceID, e.Name }, "ux_notetag_space_name").IsUnique();

            entity.Property(e => e.ID).HasColumnType("int(11)");
            entity.Property(e => e.SpaceID).HasColumnType("int(11)");
            entity.Property(e => e.Name).HasMaxLength(50).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.Color).HasMaxLength(20);
            entity.Property(e => e.CreateAt).HasColumnType("datetime");

            entity.HasOne(d => d.Space).WithMany()
                .HasForeignKey(d => d.SpaceID)
                .OnDelete(DeleteBehavior.Restrict)
                .HasConstraintName("fk_notetag_space");
        });

        modelBuilder.Entity<NoteTagLink>(entity =>
        {
            entity.HasKey(e => new { e.NoteID, e.TagID }).HasName("PRIMARY");
            entity.HasIndex(e => e.TagID, "ix_notetaglink_tag");

            entity.Property(e => e.NoteID).HasColumnType("int(11)");
            entity.Property(e => e.TagID).HasColumnType("int(11)");

            entity.HasOne(d => d.Note).WithMany()
                .HasForeignKey(d => d.NoteID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_notetaglink_note");
            entity.HasOne(d => d.Tag).WithMany()
                .HasForeignKey(d => d.TagID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_notetaglink_tag");
        });

        modelBuilder.Entity<NoteRelation>(entity =>
        {
            entity.HasKey(e => new { e.NoteLowID, e.NoteHighID }).HasName("PRIMARY");
            entity.HasIndex(e => e.NoteHighID, "ix_noterelation_high");

            entity.Property(e => e.NoteLowID).HasColumnType("int(11)");
            entity.Property(e => e.NoteHighID).HasColumnType("int(11)");
            entity.Property(e => e.CreateAt).HasColumnType("datetime");

            entity.HasOne(d => d.NoteLow).WithMany()
                .HasForeignKey(d => d.NoteLowID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_noterelation_low");
            entity.HasOne(d => d.NoteHigh).WithMany()
                .HasForeignKey(d => d.NoteHighID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_noterelation_high");
        });

        modelBuilder.Entity<NoteLink>(entity =>
        {
            entity.HasKey(e => new { e.SourceNoteID, e.TargetNoteID }).HasName("PRIMARY");
            entity.HasIndex(e => e.TargetNoteID, "ix_notelink_target");

            entity.Property(e => e.SourceNoteID).HasColumnType("int(11)");
            entity.Property(e => e.TargetNoteID).HasColumnType("int(11)");
            entity.Property(e => e.CreateAt).HasColumnType("datetime");

            entity.HasOne(d => d.Source).WithMany()
                .HasForeignKey(d => d.SourceNoteID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_notelink_source");
            entity.HasOne(d => d.Target).WithMany()
                .HasForeignKey(d => d.TargetNoteID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_notelink_target");
        });

        modelBuilder.Entity<Webhook>(entity =>
        {
            entity.HasKey(e => e.ID).HasName("PRIMARY");
            entity.HasIndex(e => e.UserID, "ix_webhook_user");

            entity.Property(e => e.ID).HasColumnType("int(11)");
            entity.Property(e => e.UserID).HasColumnType("int(11)");
            entity.Property(e => e.Name).HasMaxLength(50).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.Url).HasMaxLength(500);
            entity.Property(e => e.SecretProtected).HasMaxLength(200);
            entity.Property(e => e.Events).HasMaxLength(200);
            entity.Property(e => e.DisabledReason).HasMaxLength(200).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.CreateAt).HasColumnType("datetime");

            entity.HasOne(d => d.User).WithMany()
                .HasForeignKey(d => d.UserID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_webhook_user");
        });

        modelBuilder.Entity<WebhookDelivery>(entity =>
        {
            entity.HasKey(e => e.ID).HasName("PRIMARY");
            entity.HasIndex(e => new { e.Status, e.NextAttemptAt }, "ix_delivery_due");
            entity.HasIndex(e => new { e.WebhookID, e.CreateAt }, "ix_delivery_webhook");

            entity.Property(e => e.ID).HasColumnType("int(11)");
            entity.Property(e => e.WebhookID).HasColumnType("int(11)");
            entity.Property(e => e.EventID).HasMaxLength(36);
            entity.Property(e => e.Event).HasMaxLength(40);
            entity.Property(e => e.Payload).HasColumnType("text").UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.Status).HasMaxLength(20).HasDefaultValue(DeliveryStatus.Pending);
            entity.Property(e => e.LastStatusCode).HasColumnType("int(11)");
            entity.Property(e => e.LastError).HasMaxLength(300).UseCollation("utf8mb4_unicode_ci");
            entity.Property(e => e.NextAttemptAt).HasColumnType("datetime");
            entity.Property(e => e.CreateAt).HasColumnType("datetime");
            entity.Property(e => e.DeliveredAt).HasColumnType("datetime");

            entity.HasOne(d => d.Webhook).WithMany()
                .HasForeignKey(d => d.WebhookID)
                .OnDelete(DeleteBehavior.Cascade)
                .HasConstraintName("fk_delivery_webhook");
        });
    }
}
