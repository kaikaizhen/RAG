-- 僅供用完即丟的測試資料庫使用。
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


CREATE TABLE IF NOT EXISTS `WorkspaceNoteRevision` (
  `ID`       int(11)      NOT NULL AUTO_INCREMENT,
  `NoteID`   int(11)      NOT NULL,
  `SpaceID`  int(11)      NOT NULL,
  `Revision` int(11)      NOT NULL,
  `Title`    varchar(200) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `Content`  mediumtext   CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `Source`   varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `Kind`     varchar(20)  NOT NULL,
  `CreateAt` datetime     NOT NULL,
  PRIMARY KEY (`ID`),
  UNIQUE KEY `ux_noterev_note_rev` (`NoteID`, `Revision`),
  CONSTRAINT `fk_noterev_note` FOREIGN KEY (`NoteID`) REFERENCES `WorkspaceNote` (`ID`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;


CREATE TABLE IF NOT EXISTS `KnowledgeDraft` (
 `ID` int(11) NOT NULL AUTO_INCREMENT, `SpaceID` int(11) NOT NULL, `UserID` int(11) NOT NULL,
 `Question` text CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL, `Answer` text CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
 `QaItemTypeID` int(11) NULL, `Source` varchar(100) NOT NULL, `SourceRef` varchar(500) NULL, `ContentHash` varchar(64) NOT NULL,
 `Status` varchar(20) NOT NULL DEFAULT 'Pending', `AcceptedQuestionID` int(11) NULL, `NoteID` int(11) NULL,
 `CreateAt` datetime NOT NULL, `ReviewedAt` datetime NULL, `Version` varchar(32) NOT NULL,
 PRIMARY KEY (`ID`), KEY `ix_draft_space_user_status` (`SpaceID`,`UserID`,`Status`), KEY `ix_draft_hash` (`SpaceID`,`UserID`,`ContentHash`),
 CONSTRAINT `fk_draft_space` FOREIGN KEY (`SpaceID`) REFERENCES `Space` (`ID`),
 CONSTRAINT `fk_draft_user` FOREIGN KEY (`UserID`) REFERENCES `UserCache` (`ID`) ON DELETE CASCADE,
 CONSTRAINT `fk_draft_note` FOREIGN KEY (`NoteID`) REFERENCES `WorkspaceNote` (`ID`) ON DELETE SET NULL,
 CONSTRAINT `ck_draft_status` CHECK (`Status` IN ('Pending','Accepting','Accepted','Rejected'))
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
