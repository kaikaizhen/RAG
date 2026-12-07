-- 筆記的版本歷史（像 Git 的 commit）：每次成為正式版就留一份快照，可以往回看、比較、還原。
-- 只新增一張資料表，並為升級前已存在的每篇筆記補上「目前這一版」的快照（baseline）；不改動既有資料表。
-- 可重複執行（IF NOT EXISTS / INSERT IGNORE）。套用順序：先執行本腳本，再部署新版 API。請以 utf8mb4 連線執行。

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

-- 升級前就存在的正式筆記：把目前這一版補成歷史的第一筆（Revision 0 是只有 Draft 的新筆記，還沒有正式版，不補）
INSERT IGNORE INTO `WorkspaceNoteRevision` (`NoteID`, `SpaceID`, `Revision`, `Title`, `Content`, `Source`, `Kind`, `CreateAt`)
SELECT n.`ID`, n.`SpaceID`, n.`Revision`, n.`Title`, n.`Content`, 'web', 'baseline', n.`UpdateAt`
FROM `WorkspaceNote` n
WHERE n.`Revision` > 0;
