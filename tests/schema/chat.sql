-- 僅供用完即丟的測試資料庫使用。
DROP TABLE IF EXISTS `ChatLog`;
DROP TABLE IF EXISTS `ChatHeader`;
CREATE TABLE `ChatHeader` (
  `ID` int(11) NOT NULL AUTO_INCREMENT,
  `Name` varchar(50) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `UserID` int(11) DEFAULT NULL,
  `SpaceID` int(11) NOT NULL,
  `CreateAt` datetime NOT NULL DEFAULT current_timestamp(),
  `UpdateAt` datetime DEFAULT NULL,
  PRIMARY KEY (`ID`),
  KEY `fk_user` (`UserID`),
  KEY `ix_chatheader_space_user` (`SpaceID`, `UserID`),
  CONSTRAINT `fk_chat_user` FOREIGN KEY (`UserID`) REFERENCES `UserCache` (`ID`),
  CONSTRAINT `fk_chat_space` FOREIGN KEY (`SpaceID`) REFERENCES `Space` (`ID`)
) ENGINE=InnoDB DEFAULT CHARSET=latin1 COLLATE=latin1_swedish_ci;
CREATE TABLE `ChatLog` (
  `ID` int(11) NOT NULL AUTO_INCREMENT,
  `ChatHeaderID` int(11) NOT NULL,
  `Questions` text CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `Answer` text CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `CreateAt` datetime DEFAULT current_timestamp(),
  PRIMARY KEY (`ID`),
  KEY `fk_chat` (`ChatHeaderID`),
  CONSTRAINT `fk_chat` FOREIGN KEY (`ChatHeaderID`) REFERENCES `ChatHeader` (`ID`)
) ENGINE=InnoDB DEFAULT CHARSET=latin1 COLLATE=latin1_swedish_ci;
