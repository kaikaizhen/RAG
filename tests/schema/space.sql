-- 測試用的 Space 與 AccountSpace 資料表（需要先有 UserCache）。欄位、索引與外鍵與正式資料庫一致。
-- 只給本機用完即丟的測試資料庫使用，會先刪除同名資料表。
DROP TABLE IF EXISTS `AccountSpace`;
DROP TABLE IF EXISTS `Space`;
CREATE TABLE `Space` (
  `ID` int(11) NOT NULL AUTO_INCREMENT,
  `Key` varchar(50) NOT NULL,
  `Name` varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `IsActive` tinyint(1) NOT NULL,
  `CreateAt` datetime NOT NULL DEFAULT current_timestamp(),
  PRIMARY KEY (`ID`),
  UNIQUE KEY `ux_space_key` (`Key`)
) ENGINE=InnoDB DEFAULT CHARSET=latin1 COLLATE=latin1_swedish_ci;
CREATE TABLE `AccountSpace` (
  `ID` int(11) NOT NULL AUTO_INCREMENT,
  `UserID` int(11) NOT NULL,
  `SpaceID` int(11) NOT NULL,
  `Role` varchar(20) NOT NULL,
  `IsActive` tinyint(1) NOT NULL,
  `IsDefault` tinyint(1) NOT NULL,
  `CreateAt` datetime NOT NULL DEFAULT current_timestamp(),
  PRIMARY KEY (`ID`),
  UNIQUE KEY `ux_accountspace_user_space` (`UserID`,`SpaceID`),
  KEY `fk_accountspace_space` (`SpaceID`),
  CONSTRAINT `fk_accountspace_user` FOREIGN KEY (`UserID`) REFERENCES `UserCache` (`ID`) ON DELETE CASCADE,
  CONSTRAINT `fk_accountspace_space` FOREIGN KEY (`SpaceID`) REFERENCES `Space` (`ID`)
) ENGINE=InnoDB DEFAULT CHARSET=latin1 COLLATE=latin1_swedish_ci;
