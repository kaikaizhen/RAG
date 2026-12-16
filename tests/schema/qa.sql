-- 測試用的 QaType、QaItemType、Questions 資料表（需要先有 UserCache 與 Space）。欄位、索引與外鍵與正式資料庫一致；
-- 只給本機用完即丟的測試資料庫使用，會先刪除同名資料表。
DROP TABLE IF EXISTS `Questions`;
DROP TABLE IF EXISTS `QaItemType`;
DROP TABLE IF EXISTS `QaType`;
CREATE TABLE `QaType` (
  `ID` int(11) NOT NULL AUTO_INCREMENT,
  `NameZh` varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci DEFAULT NULL,
  `NameEn` varchar(20) DEFAULT NULL,
  `NameOther` varchar(20) DEFAULT NULL,
  `IsActive` tinyint(1) NOT NULL,
  `SpaceID` int(11) NOT NULL,
  PRIMARY KEY (`ID`),
  KEY `ix_qatype_space` (`SpaceID`),
  CONSTRAINT `fk_qatype_space` FOREIGN KEY (`SpaceID`) REFERENCES `Space` (`ID`)
) ENGINE=InnoDB DEFAULT CHARSET=latin1 COLLATE=latin1_swedish_ci;
CREATE TABLE `QaItemType` (
  `ID` int(11) NOT NULL AUTO_INCREMENT,
  `QaTypeID` int(11) NOT NULL,
  `NameZh` varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `NameEn` varchar(20) DEFAULT NULL,
  `NameOther` varchar(20) DEFAULT NULL,
  `IsActive` tinyint(1) NOT NULL,
  PRIMARY KEY (`ID`),
  KEY `fk_qatype` (`QaTypeID`),
  CONSTRAINT `fk_qatype` FOREIGN KEY (`QaTypeID`) REFERENCES `QaType` (`ID`)
) ENGINE=InnoDB DEFAULT CHARSET=latin1 COLLATE=latin1_swedish_ci;
CREATE TABLE `Questions` (
  `ID` int(11) NOT NULL AUTO_INCREMENT,
  `QaItemTypeID` int(11) NOT NULL,
  `UserID` int(11) NOT NULL,
  `SpaceID` int(11) NOT NULL,
  `Question` text CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci DEFAULT NULL,
  `Answer` text CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci DEFAULT NULL,
  `VectorID` varchar(100) DEFAULT NULL,
  `Status` varchar(20) NOT NULL DEFAULT 'Verified',
  `CreateAt` datetime NOT NULL DEFAULT current_timestamp(),
  `UpdateAt` datetime DEFAULT current_timestamp(),
  PRIMARY KEY (`ID`),
  KEY `fk_questiontype` (`QaItemTypeID`),
  KEY `fk_questionuser` (`UserID`),
  KEY `ix_questions_space_user` (`SpaceID`,`UserID`),
  CONSTRAINT `fk_questiontype` FOREIGN KEY (`QaItemTypeID`) REFERENCES `QaItemType` (`ID`),
  CONSTRAINT `fk_questionuser` FOREIGN KEY (`UserID`) REFERENCES `UserCache` (`ID`),
  CONSTRAINT `fk_questions_space` FOREIGN KEY (`SpaceID`) REFERENCES `Space` (`ID`),
  CONSTRAINT `ck_questions_status` CHECK (`Status` IN ('Verified','Stale','Inferred','Superseded'))
) ENGINE=InnoDB DEFAULT CHARSET=latin1 COLLATE=latin1_swedish_ci;
