-- 問題種類（QaType）與細項（QaItemType）改成屬於 Workspace（Space）：每個空間各自一份，不再全域共用。
--
-- 既有資料的處理（不遺失任何問題或草稿）：
--   1. 某個舊的全域種類，被哪個空間的問題（或草稿的建議種類）用到，就在那個空間複製一份（含底下所有細項），
--      並把該空間的問題與草稿改指向自己的那份；被多個空間共用的種類，每個空間各得一份。
--   2. 完全沒有被任何問題或草稿用到的舊種類，全部歸給「編號最小的空間」（通常是預設空間），使用者之後可自行刪除。
--   3. 舊的全域種類與細項在確認沒有任何引用之後刪除。
--
-- 套用順序：先執行本腳本，再部署新版 API（舊版 API 不認得 SpaceID，會把新增的種類寫成沒有空間）。
-- 請以 utf8mb4 連線執行（例如 mariadb --default-character-set=utf8mb4）。可重複執行；需要 MariaDB 10.5 以上。
-- 建議先備份 QaType、QaItemType、Questions、KnowledgeDraft 四張表。
--
-- 回復（只能還原結構，不會把各空間的副本合併回去）：
--   ALTER TABLE `QaType` DROP FOREIGN KEY `fk_qatype_space`, DROP INDEX `ix_qatype_space`, DROP COLUMN `SpaceID`;

ALTER TABLE `QaType`
  ADD COLUMN IF NOT EXISTS `SpaceID` int(11) NULL,
  ADD COLUMN IF NOT EXISTS `OriginalID` int(11) NULL;

ALTER TABLE `QaItemType`
  ADD COLUMN IF NOT EXISTS `OriginalID` int(11) NULL;

START TRANSACTION;

-- 哪些（舊種類, 空間）需要一份副本
CREATE TEMPORARY TABLE IF NOT EXISTS `tmp_type_space` (
  `OldTypeID` int(11) NOT NULL,
  `SpaceID`   int(11) NOT NULL,
  PRIMARY KEY (`OldTypeID`, `SpaceID`)
);
DELETE FROM `tmp_type_space`;

INSERT IGNORE INTO `tmp_type_space` (`OldTypeID`, `SpaceID`)
  SELECT DISTINCT it.`QaTypeID`, q.`SpaceID`
  FROM `Questions` q
  JOIN `QaItemType` it ON it.`ID` = q.`QaItemTypeID`
  JOIN `QaType` t ON t.`ID` = it.`QaTypeID` AND t.`SpaceID` IS NULL;

INSERT IGNORE INTO `tmp_type_space` (`OldTypeID`, `SpaceID`)
  SELECT DISTINCT it.`QaTypeID`, d.`SpaceID`
  FROM `KnowledgeDraft` d
  JOIN `QaItemType` it ON it.`ID` = d.`QaItemTypeID`
  JOIN `QaType` t ON t.`ID` = it.`QaTypeID` AND t.`SpaceID` IS NULL
  WHERE d.`QaItemTypeID` IS NOT NULL;

-- 沒有任何人用到的舊種類：歸給編號最小的空間
INSERT IGNORE INTO `tmp_type_space` (`OldTypeID`, `SpaceID`)
  SELECT t.`ID`, (SELECT MIN(`ID`) FROM `Space`)
  FROM `QaType` t
  WHERE t.`SpaceID` IS NULL
    AND t.`ID` NOT IN (SELECT `OldTypeID` FROM (SELECT `OldTypeID` FROM `tmp_type_space`) used)
    AND (SELECT MIN(`ID`) FROM `Space`) IS NOT NULL;

-- 複製種類
INSERT INTO `QaType` (`NameZh`, `NameEn`, `NameOther`, `IsActive`, `SpaceID`, `OriginalID`)
  SELECT t.`NameZh`, t.`NameEn`, t.`NameOther`, t.`IsActive`, p.`SpaceID`, t.`ID`
  FROM `QaType` t
  JOIN `tmp_type_space` p ON p.`OldTypeID` = t.`ID`
  WHERE t.`SpaceID` IS NULL;

-- 複製細項到各自的副本種類底下
INSERT INTO `QaItemType` (`QaTypeID`, `NameZh`, `NameEn`, `NameOther`, `IsActive`, `OriginalID`)
  SELECT nt.`ID`, it.`NameZh`, it.`NameEn`, it.`NameOther`, it.`IsActive`, it.`ID`
  FROM `QaItemType` it
  JOIN `QaType` ot ON ot.`ID` = it.`QaTypeID` AND ot.`SpaceID` IS NULL
  JOIN `QaType` nt ON nt.`OriginalID` = ot.`ID` AND nt.`SpaceID` IS NOT NULL;

-- 問題與草稿改指向「自己空間」的那一份
UPDATE `Questions` q
  JOIN `QaItemType` oi ON oi.`ID` = q.`QaItemTypeID`
  JOIN `QaType` ot ON ot.`ID` = oi.`QaTypeID` AND ot.`SpaceID` IS NULL
  JOIN `QaType` nt ON nt.`OriginalID` = ot.`ID` AND nt.`SpaceID` = q.`SpaceID`
  JOIN `QaItemType` ni ON ni.`QaTypeID` = nt.`ID` AND ni.`OriginalID` = oi.`ID`
  SET q.`QaItemTypeID` = ni.`ID`;

UPDATE `KnowledgeDraft` d
  JOIN `QaItemType` oi ON oi.`ID` = d.`QaItemTypeID`
  JOIN `QaType` ot ON ot.`ID` = oi.`QaTypeID` AND ot.`SpaceID` IS NULL
  JOIN `QaType` nt ON nt.`OriginalID` = ot.`ID` AND nt.`SpaceID` = d.`SpaceID`
  JOIN `QaItemType` ni ON ni.`QaTypeID` = nt.`ID` AND ni.`OriginalID` = oi.`ID`
  SET d.`QaItemTypeID` = ni.`ID`;

-- 還有任何問題或草稿指著舊的全域種類，就不能刪：讓下面的 DELETE 因外鍵失敗（問題一定有外鍵），而不是默默遺失
DELETE it FROM `QaItemType` it
  JOIN `QaType` t ON t.`ID` = it.`QaTypeID` AND t.`SpaceID` IS NULL;
DELETE FROM `QaType` WHERE `SpaceID` IS NULL;

COMMIT;

ALTER TABLE `QaType`
  MODIFY `SpaceID` int(11) NOT NULL,
  ADD KEY IF NOT EXISTS `ix_qatype_space` (`SpaceID`),
  ADD CONSTRAINT `fk_qatype_space` FOREIGN KEY IF NOT EXISTS (`SpaceID`) REFERENCES `Space` (`ID`),
  DROP COLUMN IF EXISTS `OriginalID`;

ALTER TABLE `QaItemType`
  DROP COLUMN IF EXISTS `OriginalID`;
