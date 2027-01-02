#ifndef COMMONSAFE_RESOURCE_H
#define COMMONSAFE_RESOURCE_H

// Windows resource scripts require integer macros; C++ uses typed constants.
// Keep corresponding numeric identifiers identical in both representations.
#ifdef RC_INVOKED
#define IDD_MAIN 101
#define IDC_STATUS 1001
#define IDC_OPEN 1002
#define IDD_PASSWORD 102
#define IDC_PASSWORD 1003
#define IDC_SEARCH_LABEL 1004
#define IDC_SEARCH 1005
#define IDC_ENTRIES 1006
#define IDC_USERNAME 1007
#define IDC_URL 1008
#define IDC_ENTRY_PASSWORD 1009
#define IDC_REVEAL 1010
#define IDC_SHOW_CODE 1011
#define IDC_CODE 1012
#define IDC_DRAFT_NAME 1013
#define IDC_DRAFT_CREATE 1014
#define IDC_DRAFT_LIST 1015
#define IDC_DRAFT_RESUME 1016
#define IDC_DRAFT_TITLE 1017
#define IDC_DRAFT_ADD 1018
#define IDC_DRAFT_RENAME 1019
#define IDC_DRAFT_DELETE_CONFIRM 1020
#define IDC_DRAFT_DELETE 1021
#define IDC_DRAFT_SAVE 1022
#define IDC_DRAFT_NOTES 1023
#define IDC_DRAFT_PASSWORD 1024
#define IDC_DRAFT_REPLACE_PASSWORD 1025
#define IDC_DRAFT_GENERATE 1026
#define IDC_DRAFT_APPLY 1027
#define IDC_DRAFT_TOTP_URI 1028
#define IDC_DRAFT_TOTP_SET 1029
#define IDC_DRAFT_TOTP_REMOVE 1030
#define IDC_DRAFT_EMAIL_LABEL 1031
#define IDC_DRAFT_EMAIL_VIEW 1032
#define IDC_DRAFT_EMAIL_REVEAL 1033
#define IDC_DRAFT_EMAIL_INPUT 1034
#define IDC_DRAFT_EMAIL_SET 1035
#define IDC_DRAFT_EMAIL_REMOVE 1036
#define IDC_DRAFT_FAVORITE 1037
#define IDC_ORG_OPEN 1038
#define IDC_ORG_DIRECT_LABEL 1039
#define IDC_ORG_DIRECT 1040
#define IDC_ORG_TAGS 1041
#define IDC_ORG_INHERITED_LABEL 1042
#define IDC_ORG_INHERITED 1043
#define IDC_ORG_EXPIRY_LABEL 1044
#define IDC_ORG_EXPIRY 1045
#define IDC_ORG_SET 1046
#define IDC_ORG_NEVER 1047
#define IDC_ORG_GROUP_LABEL 1048
#define IDC_ORG_GROUP 1049
#define IDC_ORG_MOVE 1050
#define IDC_ORG_NAME_LABEL 1051
#define IDC_ORG_NAME 1052
#define IDC_ORG_CREATE 1053
#define IDC_ORG_RENAME 1054
#define IDC_DRAFT_NOTES_LABEL 1055
#define IDC_DRAFT_TOTP_LABEL 1056
#define IDC_DRAFT_EMAIL_INPUT_LABEL 1057
#define IDC_CUSTOM_OPEN 1058
#define IDC_CUSTOM_LIST_LABEL 1059
#define IDC_CUSTOM_LIST 1060
#define IDC_CUSTOM_VIEW 1061
#define IDC_CUSTOM_SHOW 1062
#define IDC_CUSTOM_NAME_LABEL 1063
#define IDC_CUSTOM_NAME 1064
#define IDC_CUSTOM_VALUE_LABEL 1065
#define IDC_CUSTOM_INPUT 1066
#define IDC_CUSTOM_PROTECT 1067
#define IDC_CUSTOM_ADD 1068
#define IDC_CUSTOM_SET 1069
#define IDC_CUSTOM_RENAME 1070
#define IDC_CUSTOM_REMOVE 1071
#define IDC_ATTACH_OPEN 1072
#define IDC_ATTACH_LABEL 1073
#define IDC_ATTACH_LIST 1074
#define IDC_ATTACH_ADD 1075
#define IDC_ATTACH_REPLACE 1076
#define IDC_ATTACH_REMOVE 1077
#define IDC_REC_OPEN 1078
#define IDC_REC_HISTORY_LABEL 1079
#define IDC_REC_USAGE 1080
#define IDC_REC_HISTORY 1081
#define IDC_REC_RESTORE 1082
#define IDC_REC_CONFIRM 1083
#define IDC_REC_REMOVE 1084
#define IDC_REC_BIN_LABEL 1085
#define IDC_REC_BIN 1086
#define IDC_REC_PARENT 1087
#define IDC_REC_RECOVER 1088
#define IDC_ICON_OPEN 1089
#define IDC_ICON_CURRENT_LABEL 1090
#define IDC_ICON_CURRENT 1091
#define IDC_ICON_LIST_LABEL 1092
#define IDC_ICON_LIST 1093
#define IDC_ICON_APPLY 1094
#define IDC_DRAFT_CLOSE_NOTICE 1095
#define IDC_DRAFT_KEEP_OPEN 1096
#define IDC_DRAFT_DISCARD_CLOSE 1097
#define IDC_WORKSPACE_TITLE 1098
#define IDC_ENTRIES_HEADING 1099
#define IDC_DETAILS_HEADING 1100
#define IDC_GROUPS_HEADING 1101
#define IDC_GROUP_NAV 1102
#define IDC_GO_TO_GROUP 1103
#define IDC_WORKSPACE_HEADER_SEPARATOR 1104
#define IDC_WORKSPACE_GROUP_SEPARATOR 1105
#define IDC_WORKSPACE_DETAIL_SEPARATOR 1106
#define IDC_WORKSPACE_USER_LABEL 1107
#define IDC_WORKSPACE_URL_LABEL 1108
#define IDC_WORKSPACE_PASSWORD_LABEL 1109
#define IDC_WORKSPACE_FIELD_SEPARATOR 1110
#define IDC_WORKSPACE_FOOTER_SEPARATOR 1111
#define IDD_NAMES 103
#define IDC_NAMES_LIST 1112
#define IDC_NAMES_EDIT 1113
#define IDC_NAMES_ADD 1114
#define IDC_NAMES_REOPEN 1115
#define IDC_NAMES_FORGET 1116
#define IDC_NAMES_STATUS 1117
#define IDD_CREATE_PASSWORD 104
#define IDC_NAMES_CREATE 1118
#define IDC_PASSWORD_CONFIRM 1119
#define IDC_CREATE_STATUS 1120
#define IDC_COPY_EDIT 1121
#define IDC_COPY_FIELD_LABEL 1122
#define IDC_COPY_FIELD 1123
#define IDC_COPY_VALUE_LABEL 1124
#define IDC_COPY_VALUE 1125
#define IDC_COPY_FOLDER_LABEL 1126
#define IDC_COPY_FOLDER 1127
#define IDC_COPY_NAME_LABEL 1128
#define IDC_COPY_NAME 1129
#define IDC_COPY_MASTER_LABEL 1130
#define IDC_COPY_MASTER 1131
#define IDC_COPY_SAVE 1132
#define IDC_COPY_CANCEL 1133
#define IDC_COPY_NOTICE 1134
#define IDC_ADD_ENTRY 1135
#define IDC_ADD_USERNAME_LABEL 1136
#define IDC_ADD_USERNAME 1137
#define IDC_ADD_URL_LABEL 1138
#define IDC_ADD_URL 1139
#define IDC_ADD_PASSWORD_LABEL 1140
#define IDC_ADD_PASSWORD 1141
#define IDC_PANE_NAV 1142
#else
inline constexpr int IDD_MAIN = 101;
inline constexpr int IDC_STATUS = 1001;
inline constexpr int IDC_OPEN = 1002;
inline constexpr int IDD_PASSWORD = 102;
inline constexpr int IDC_PASSWORD = 1003;
inline constexpr int IDC_SEARCH_LABEL = 1004;
inline constexpr int IDC_SEARCH = 1005;
inline constexpr int IDC_ENTRIES = 1006;
inline constexpr int IDC_USERNAME = 1007;
inline constexpr int IDC_URL = 1008;
inline constexpr int IDC_ENTRY_PASSWORD = 1009;
inline constexpr int IDC_REVEAL = 1010;
inline constexpr int IDC_SHOW_CODE = 1011;
inline constexpr int IDC_CODE = 1012;
inline constexpr int IDC_DRAFT_NAME = 1013;
inline constexpr int IDC_DRAFT_CREATE = 1014;
inline constexpr int IDC_DRAFT_LIST = 1015;
inline constexpr int IDC_DRAFT_RESUME = 1016;
inline constexpr int IDC_DRAFT_TITLE = 1017;
inline constexpr int IDC_DRAFT_ADD = 1018;
inline constexpr int IDC_DRAFT_RENAME = 1019;
inline constexpr int IDC_DRAFT_DELETE_CONFIRM = 1020;
inline constexpr int IDC_DRAFT_DELETE = 1021;
inline constexpr int IDC_DRAFT_SAVE = 1022;
inline constexpr int IDC_DRAFT_NOTES = 1023;
inline constexpr int IDC_DRAFT_PASSWORD = 1024;
inline constexpr int IDC_DRAFT_REPLACE_PASSWORD = 1025;
inline constexpr int IDC_DRAFT_GENERATE = 1026;
inline constexpr int IDC_DRAFT_APPLY = 1027;
inline constexpr int IDC_DRAFT_TOTP_URI = 1028;
inline constexpr int IDC_DRAFT_TOTP_SET = 1029;
inline constexpr int IDC_DRAFT_TOTP_REMOVE = 1030;
inline constexpr int IDC_DRAFT_EMAIL_LABEL = 1031;
inline constexpr int IDC_DRAFT_EMAIL_VIEW = 1032;
inline constexpr int IDC_DRAFT_EMAIL_REVEAL = 1033;
inline constexpr int IDC_DRAFT_EMAIL_INPUT = 1034;
inline constexpr int IDC_DRAFT_EMAIL_SET = 1035;
inline constexpr int IDC_DRAFT_EMAIL_REMOVE = 1036;
inline constexpr int IDC_DRAFT_FAVORITE = 1037;
inline constexpr int IDC_ORG_OPEN = 1038;
inline constexpr int IDC_ORG_DIRECT_LABEL = 1039;
inline constexpr int IDC_ORG_DIRECT = 1040;
inline constexpr int IDC_ORG_TAGS = 1041;
inline constexpr int IDC_ORG_INHERITED_LABEL = 1042;
inline constexpr int IDC_ORG_INHERITED = 1043;
inline constexpr int IDC_ORG_EXPIRY_LABEL = 1044;
inline constexpr int IDC_ORG_EXPIRY = 1045;
inline constexpr int IDC_ORG_SET = 1046;
inline constexpr int IDC_ORG_NEVER = 1047;
inline constexpr int IDC_ORG_GROUP_LABEL = 1048;
inline constexpr int IDC_ORG_GROUP = 1049;
inline constexpr int IDC_ORG_MOVE = 1050;
inline constexpr int IDC_ORG_NAME_LABEL = 1051;
inline constexpr int IDC_ORG_NAME = 1052;
inline constexpr int IDC_ORG_CREATE = 1053;
inline constexpr int IDC_ORG_RENAME = 1054;
inline constexpr int IDC_DRAFT_NOTES_LABEL = 1055;
inline constexpr int IDC_DRAFT_TOTP_LABEL = 1056;
inline constexpr int IDC_DRAFT_EMAIL_INPUT_LABEL = 1057;
inline constexpr int IDC_CUSTOM_OPEN = 1058;
inline constexpr int IDC_CUSTOM_LIST_LABEL = 1059;
inline constexpr int IDC_CUSTOM_LIST = 1060;
inline constexpr int IDC_CUSTOM_VIEW = 1061;
inline constexpr int IDC_CUSTOM_SHOW = 1062;
inline constexpr int IDC_CUSTOM_NAME_LABEL = 1063;
inline constexpr int IDC_CUSTOM_NAME = 1064;
inline constexpr int IDC_CUSTOM_VALUE_LABEL = 1065;
inline constexpr int IDC_CUSTOM_INPUT = 1066;
inline constexpr int IDC_CUSTOM_PROTECT = 1067;
inline constexpr int IDC_CUSTOM_ADD = 1068;
inline constexpr int IDC_CUSTOM_SET = 1069;
inline constexpr int IDC_CUSTOM_RENAME = 1070;
inline constexpr int IDC_CUSTOM_REMOVE = 1071;
inline constexpr int IDC_ATTACH_OPEN = 1072;
inline constexpr int IDC_ATTACH_LABEL = 1073;
inline constexpr int IDC_ATTACH_LIST = 1074;
inline constexpr int IDC_ATTACH_ADD = 1075;
inline constexpr int IDC_ATTACH_REPLACE = 1076;
inline constexpr int IDC_ATTACH_REMOVE = 1077;
inline constexpr int IDC_REC_OPEN = 1078;
inline constexpr int IDC_REC_HISTORY_LABEL = 1079;
inline constexpr int IDC_REC_USAGE = 1080;
inline constexpr int IDC_REC_HISTORY = 1081;
inline constexpr int IDC_REC_RESTORE = 1082;
inline constexpr int IDC_REC_CONFIRM = 1083;
inline constexpr int IDC_REC_REMOVE = 1084;
inline constexpr int IDC_REC_BIN_LABEL = 1085;
inline constexpr int IDC_REC_BIN = 1086;
inline constexpr int IDC_REC_PARENT = 1087;
inline constexpr int IDC_REC_RECOVER = 1088;
inline constexpr int IDC_ICON_OPEN = 1089;
inline constexpr int IDC_ICON_CURRENT_LABEL = 1090;
inline constexpr int IDC_ICON_CURRENT = 1091;
inline constexpr int IDC_ICON_LIST_LABEL = 1092;
inline constexpr int IDC_ICON_LIST = 1093;
inline constexpr int IDC_ICON_APPLY = 1094;
inline constexpr int IDC_DRAFT_CLOSE_NOTICE = 1095;
inline constexpr int IDC_DRAFT_KEEP_OPEN = 1096;
inline constexpr int IDC_DRAFT_DISCARD_CLOSE = 1097;
inline constexpr int IDC_WORKSPACE_TITLE = 1098;
inline constexpr int IDC_ENTRIES_HEADING = 1099;
inline constexpr int IDC_DETAILS_HEADING = 1100;
inline constexpr int IDC_GROUPS_HEADING = 1101;
inline constexpr int IDC_GROUP_NAV = 1102;
inline constexpr int IDC_GO_TO_GROUP = 1103;
inline constexpr int IDC_WORKSPACE_HEADER_SEPARATOR = 1104;
inline constexpr int IDC_WORKSPACE_GROUP_SEPARATOR = 1105;
inline constexpr int IDC_WORKSPACE_DETAIL_SEPARATOR = 1106;
inline constexpr int IDC_WORKSPACE_USER_LABEL = 1107;
inline constexpr int IDC_WORKSPACE_URL_LABEL = 1108;
inline constexpr int IDC_WORKSPACE_PASSWORD_LABEL = 1109;
inline constexpr int IDC_WORKSPACE_FIELD_SEPARATOR = 1110;
inline constexpr int IDC_WORKSPACE_FOOTER_SEPARATOR = 1111;
inline constexpr int IDD_NAMES = 103;
inline constexpr int IDC_NAMES_LIST = 1112;
inline constexpr int IDC_NAMES_EDIT = 1113;
inline constexpr int IDC_NAMES_ADD = 1114;
inline constexpr int IDC_NAMES_REOPEN = 1115;
inline constexpr int IDC_NAMES_FORGET = 1116;
inline constexpr int IDC_NAMES_STATUS = 1117;
inline constexpr int IDD_CREATE_PASSWORD = 104;
inline constexpr int IDC_NAMES_CREATE = 1118;
inline constexpr int IDC_PASSWORD_CONFIRM = 1119;
inline constexpr int IDC_CREATE_STATUS = 1120;
inline constexpr int IDC_COPY_EDIT = 1121;
inline constexpr int IDC_COPY_FIELD_LABEL = 1122;
inline constexpr int IDC_COPY_FIELD = 1123;
inline constexpr int IDC_COPY_VALUE_LABEL = 1124;
inline constexpr int IDC_COPY_VALUE = 1125;
inline constexpr int IDC_COPY_FOLDER_LABEL = 1126;
inline constexpr int IDC_COPY_FOLDER = 1127;
inline constexpr int IDC_COPY_NAME_LABEL = 1128;
inline constexpr int IDC_COPY_NAME = 1129;
inline constexpr int IDC_COPY_MASTER_LABEL = 1130;
inline constexpr int IDC_COPY_MASTER = 1131;
inline constexpr int IDC_COPY_SAVE = 1132;
inline constexpr int IDC_COPY_CANCEL = 1133;
inline constexpr int IDC_COPY_NOTICE = 1134;
inline constexpr int IDC_ADD_ENTRY = 1135;
inline constexpr int IDC_ADD_USERNAME_LABEL = 1136;
inline constexpr int IDC_ADD_USERNAME = 1137;
inline constexpr int IDC_ADD_URL_LABEL = 1138;
inline constexpr int IDC_ADD_URL = 1139;
inline constexpr int IDC_ADD_PASSWORD_LABEL = 1140;
inline constexpr int IDC_ADD_PASSWORD = 1141;
inline constexpr int IDC_PANE_NAV = 1142;
#endif

#endif
