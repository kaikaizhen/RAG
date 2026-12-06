-- Workspace Markdown 筆記（WorkspaceNote）、筆記資料夾（NoteFolder，可巢狀）、筆記標籤（NoteTag / NoteTagLink）、
-- 筆記關聯（NoteRelation），以及草稿與來源筆記的關聯（KnowledgeDraft.NoteID）。
--
-- 新增資料表與一個可為 NULL 的欄位；不改動既有資料。筆記不進向量資料庫。
-- 套用順序：先執行本腳本，再部署新版 API。請以 utf8mb4 連線執行（例如 mariadb --default-character-set=utf8mb4）。
-- 可重複執行（IF NOT EXISTS）；需要 MariaDB 10.5 以上。
--
-- 回復（已索引的問答不受影響，它們不引用草稿或筆記）：
--   ALTER TABLE `KnowledgeDraft` DROP FOREIGN KEY `fk_draft_note`, DROP INDEX `ix_draft_note`, DROP COLUMN `NoteID`;
--   DROP TABLE `NoteLink`;
--   DROP TABLE `NoteRelation`;
--   DROP TABLE `NoteTagLink`;
--   DROP TABLE `NoteTag`;
--   DROP TABLE `WorkspaceNote`;
--   DROP TABLE `NoteFolder`;

-- 資料夾樹：ParentID 為 NULL 表示最上層；同一個上層底下的名稱不重複由 API 檢查（NULL 在唯一鍵裡不算相同）
CREATE TABLE IF NOT EXISTS `NoteFolder` (
  `ID`       int(11)      NOT NULL AUTO_INCREMENT,
  `SpaceID`  int(11)      NOT NULL,
  `ParentID` int(11)      NULL,
  `Name`     varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `CreateAt` datetime     NOT NULL,
  PRIMARY KEY (`ID`),
  KEY `ix_notefolder_space_parent` (`SpaceID`, `ParentID`),
  KEY `fk_notefolder_parent` (`ParentID`),
  CONSTRAINT `fk_notefolder_space`  FOREIGN KEY (`SpaceID`)  REFERENCES `Space` (`ID`),
  CONSTRAINT `fk_notefolder_parent` FOREIGN KEY (`ParentID`) REFERENCES `NoteFolder` (`ID`) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `WorkspaceNote` (
  `ID`          int(11)       NOT NULL AUTO_INCREMENT,
  `SpaceID`     int(11)       NOT NULL,
  `UserID`      int(11)       NOT NULL,
  `Title`       varchar(200)  CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `Content`     mediumtext    CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `SourceKey`   varchar(200)  CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NULL,
  `FolderID`    int(11)       NULL,
  `ContentHash` varchar(64)   NOT NULL,
  `CreateAt`    datetime      NOT NULL,
  `UpdateAt`    datetime      NOT NULL,
  `Version`     varchar(32)   NOT NULL,
  `Revision`    int(11)       NOT NULL DEFAULT 1,
  `PendingTitle`        varchar(200) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NULL,
  `PendingContent`      mediumtext   CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NULL,
  `PendingSource`       varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NULL,
  `PendingBaseRevision` int(11)      NULL,
  `PendingSequence`     int(11)      NOT NULL DEFAULT 0,
  `PendingUpdateAt`     datetime     NULL,
  PRIMARY KEY (`ID`),
  UNIQUE KEY `ux_note_space_source` (`SpaceID`, `SourceKey`),
  KEY `ix_note_hash` (`SpaceID`, `ContentHash`),
  KEY `ix_note_space_update` (`SpaceID`, `UpdateAt`),
  KEY `ix_note_space_folder` (`SpaceID`, `FolderID`),
  KEY `fk_note_user` (`UserID`),
  CONSTRAINT `fk_note_space` FOREIGN KEY (`SpaceID`) REFERENCES `Space` (`ID`),
  CONSTRAINT `fk_note_folder` FOREIGN KEY (`FolderID`) REFERENCES `NoteFolder` (`ID`) ON DELETE SET NULL,
  CONSTRAINT `fk_note_user`  FOREIGN KEY (`UserID`)  REFERENCES `UserCache` (`ID`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `NoteTag` (
  `ID`       int(11)     NOT NULL AUTO_INCREMENT,
  `SpaceID`  int(11)     NOT NULL,
  `Name`     varchar(50) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `Color`    varchar(20) NULL,
  `CreateAt` datetime    NOT NULL,
  PRIMARY KEY (`ID`),
  UNIQUE KEY `ux_notetag_space_name` (`SpaceID`, `Name`),
  CONSTRAINT `fk_notetag_space` FOREIGN KEY (`SpaceID`) REFERENCES `Space` (`ID`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `NoteTagLink` (
  `NoteID` int(11) NOT NULL,
  `TagID`  int(11) NOT NULL,
  PRIMARY KEY (`NoteID`, `TagID`),
  KEY `ix_notetaglink_tag` (`TagID`),
  CONSTRAINT `fk_notetaglink_note` FOREIGN KEY (`NoteID`) REFERENCES `WorkspaceNote` (`ID`) ON DELETE CASCADE,
  CONSTRAINT `fk_notetaglink_tag`  FOREIGN KEY (`TagID`)  REFERENCES `NoteTag` (`ID`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- 雙向關聯：一組關係只存一列，編號小的在 NoteLowID（CHECK 保證），A→B 與 B→A 是同一筆
CREATE TABLE IF NOT EXISTS `NoteRelation` (
  `NoteLowID`  int(11)  NOT NULL,
  `NoteHighID` int(11)  NOT NULL,
  `CreateAt`   datetime NOT NULL,
  PRIMARY KEY (`NoteLowID`, `NoteHighID`),
  KEY `ix_noterelation_high` (`NoteHighID`),
  CONSTRAINT `fk_noterelation_low`  FOREIGN KEY (`NoteLowID`)  REFERENCES `WorkspaceNote` (`ID`) ON DELETE CASCADE,
  CONSTRAINT `fk_noterelation_high` FOREIGN KEY (`NoteHighID`) REFERENCES `WorkspaceNote` (`ID`) ON DELETE CASCADE,
  CONSTRAINT `ck_noterelation_order` CHECK (`NoteLowID` < `NoteHighID`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- 內文裡的筆記引用（[[#12|顯示文字]]）：儲存正式內容時依內文重新計算，用來顯示「引用了誰」與「被誰引用」
CREATE TABLE IF NOT EXISTS `NoteLink` (
  `SourceNoteID` int(11)  NOT NULL,
  `TargetNoteID` int(11)  NOT NULL,
  `CreateAt`     datetime NOT NULL,
  PRIMARY KEY (`SourceNoteID`, `TargetNoteID`),
  KEY `ix_notelink_target` (`TargetNoteID`),
  CONSTRAINT `fk_notelink_source` FOREIGN KEY (`SourceNoteID`) REFERENCES `WorkspaceNote` (`ID`) ON DELETE CASCADE,
  CONSTRAINT `fk_notelink_target` FOREIGN KEY (`TargetNoteID`) REFERENCES `WorkspaceNote` (`ID`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

ALTER TABLE `KnowledgeDraft`
  ADD COLUMN IF NOT EXISTS `NoteID` int(11) NULL AFTER `AcceptedQuestionID`,
  ADD KEY IF NOT EXISTS `ix_draft_note` (`NoteID`),
  ADD CONSTRAINT `fk_draft_note` FOREIGN KEY IF NOT EXISTS (`NoteID`) REFERENCES `WorkspaceNote` (`ID`) ON DELETE SET NULL;
